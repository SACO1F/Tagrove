mod ai;
mod ai_review;
#[cfg(test)]
mod ai_review_tests;
mod ai_worker;
mod annotation;
#[cfg(test)]
mod auto_tag_tests;
mod auto_tags;
mod backup;
#[cfg(test)]
mod beta2_tests;
mod cache;
mod capture;
mod capture_options;
mod web_reading;
mod web_browser;
pub mod capture_bridge;
pub mod capture_browser;
mod db;
mod notebook_state;
mod floating;
mod desktop;
mod fsops;
pub mod image_capture;
mod model;
mod natural_filter;
mod query_plan;
mod query_parser;
mod query_dates;
mod query_merge;
mod filter_spec;
mod retrieval;
mod visual_scope;
mod visual_host;
mod visual_capability;
mod visual_index;
mod visual_region;
mod visual_region_cache;
mod visual_region_query;
mod visual_tasks;
mod visual_coverage;
mod visual_query;
mod anchors;
mod content_chunks;
mod embedding_store;
mod semantic_batches;
mod projects;
mod questions;
mod question_matches;
mod question_feedback;
mod question_findings;
mod question_schedule;
mod board_export;
mod boards;
mod branches;
mod decisions;
mod methods;
#[cfg(any(windows, test))]
mod external_read;
#[cfg(windows)]
mod external_pipe;
mod boards_store;
mod boards_history;
#[cfg(test)]
mod boards_history_tests;
#[cfg(test)]
mod boards_store_tests;
mod project_import;
mod memory_events;
mod evidence_refs;
mod research;
mod research_runs;
mod preferences;
mod preference_rank;
mod preference_signals;
mod preference_query;
mod operation_log;
mod office;
mod office_layout;
mod path_repair;
mod pdf_index;
#[cfg(test)]
mod performance_tests;
mod reader_state;
mod reader_cache;
mod search;
mod search_quality;
mod semantic;
mod shell_target;
mod support;
mod tag_aliases;
mod tag_export;
mod tag_groups;
mod tag_organize;
#[cfg(test)]
mod tests;
mod text_document;
mod worker_protocol;
mod ocr;
mod transfer;
#[cfg(test)]
mod transfer_tests;
mod watch;
mod window_geometry;

use crate::{db::Store, model::*};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

// Network inference runs outside the Store guard; prepare and commit both revalidate.
fn execute_search(state: &AppState, v: &Value) -> Result<Value> {
    let request = retrieval::Request::parse(v)?;
    let (q, mut local, context) = {
        let s = state.store()?;
        let q = request.prepare(&s)?;
        if !q.semantic_session.is_empty() {
            if !q.semantic_session.starts_with("search:") {
                return Err(err("SEMANTIC_EXPIRED", "请重新发送智能补充"));
            }
            return state.retrieval.resolve(&s, &q);
        }
        if q.search_mode == "semantic" && request.retrieval == "local" {
            return Err(err("INVALID_FILTER", "语义查询需要明确发送智能补充"));
        }
        let mut local_query = q.clone();
        if local_query.search_mode == "semantic" { local_query.search_mode = "unified".into(); }
        let mut local = s.query(&local_query)?;
        local["query"] = serde_json::to_value(&local_query).map_err(|e| err("INTERNAL_ERROR", e))?;
        local["fingerprint"] = json!(retrieval::fingerprint(&q));
        local["session"] = json!("");
        local["modelRequests"] = json!(0);
        if request.retrieval == "local" { return Ok(local); }
        if q.text.trim().is_empty() || q.search_scope == "name" || !["unified", "semantic"].contains(&q.search_mode.as_str()) {
            return Err(err("INVALID_FILTER", "智能补充需要非空内容查询与兼容的检索范围"));
        }
        let c = s.semantic_config()?;
        let context = if !c.enabled || s.semantic_ready_scoped(&c, &q)? == 0 {
            None
        } else {
            Some((c, ai::read_secret(&s.root, "semantic-key.dpapi")?, retrieval::data_stamp(&s)?, state.semantic.epoch.load(Ordering::SeqCst), state.retrieval.epoch.load(Ordering::SeqCst)))
        };
        (q, local, context)
    };
    let Some((c, key, stamp, epoch, search_epoch)) = context else {
        local["searchWarning"] = json!("智能补充未开启或没有可用索引，已保留本地搜索结果");
        return Ok(local);
    };
    let vectors = semantic::embed(&c, &key, &[q.text.trim().to_string()]);
    let s = state.store()?;
    request.prepare(&s)?;
    if state.semantic.epoch.load(Ordering::SeqCst) != epoch || state.retrieval.epoch.load(Ordering::SeqCst) != search_epoch || s.semantic_config()? != c || retrieval::data_stamp(&s)? != stamp {
        let mut fresh = q.clone(); fresh.semantic_session.clear();
        if fresh.search_mode == "semantic" { fresh.search_mode = "unified".into(); }
        local = s.query(&fresh)?;
        local["query"] = json!(fresh);
        local["session"] = json!("");
        local["searchWarning"] = json!("智能补充已取消，或设置、资料、索引已变化；已保留当前本地结果");
        local["modelRequests"] = json!(1);
        return Ok(local);
    }
    let vectors = match vectors {
        Ok(vectors) => vectors,
        Err(error) => {
            local["searchWarning"] = json!(error);
            local["modelRequests"] = json!(1);
            return Ok(local);
        }
    };
    let hits = s.semantic_rank_scoped(&c, &vectors[0], &q)?;
    let hits = retrieval::scoped_hits(&s, &q, hits)?;
    let token = state.retrieval.remember(&s, &q, &c, hits, &request.ranking)?;
    let mut page = q.clone(); page.semantic_session = token.clone();
    let mut result = state.retrieval.resolve(&s, &page)?;
    result["query"] = json!(page);
    result["session"] = json!(token);
    result["fingerprint"] = json!(retrieval::fingerprint(&q));
    result["model"] = json!(c.model);
    result["modelRequests"] = json!(1);
    Ok(result)
}

#[derive(Clone)]
pub struct AppState {
    store: Arc<Mutex<Store>>,
    #[cfg(windows)]
    external_pipe: Arc<external_pipe::Control>,
    jobs: Arc<Mutex<HashMap<String, (ImportJob, Arc<AtomicBool>)>>>,
    drag_active: Arc<AtomicBool>,
    drag_cancel: Arc<AtomicBool>,
    ai_generation: Arc<AtomicU64>,
    research_draft: Arc<Mutex<Option<(String, u64, research_runs::Draft)>>>,
    transfer: Arc<transfer::Control>,
    repair: Arc<path_repair::Control>,
    watch: Arc<watch::Control>,
    refreshing: Arc<AtomicBool>,
    reader_cache: Arc<reader_cache::ReaderCache>,
    semantic: Arc<semantic::Control>,
    retrieval: Arc<retrieval::Control>,
    ocr: Arc<ocr::Control>,
    visual: Arc<visual_tasks::Control>,
    query_service:Arc<visual_query_service::Service>,
    region_service:Arc<visual_region_query::Service>,
    query_exit_pending:Arc<AtomicBool>,
}
impl AppState {
    fn new(root: &Path) -> Result<Self> {
        let store=Store::open(root)?;
        let query=Arc::new(visual_query::Control::default());
        let _=ocr::recover(root);
        Ok(Self {
            store: Arc::new(Mutex::new(store)),
            #[cfg(windows)]
            external_pipe: Arc::default(),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            drag_active: Arc::new(AtomicBool::new(false)),
            drag_cancel: Arc::new(AtomicBool::new(false)),
            ai_generation: Arc::new(AtomicU64::new(0)),
            research_draft: Arc::new(Mutex::new(None)),
            transfer: Arc::new(transfer::Control::default()),
            repair: Arc::new(path_repair::Control::default()),
            watch: Arc::new(watch::Control::default()),
            refreshing: Arc::new(AtomicBool::new(false)),
            reader_cache: Arc::default(),
            semantic: Arc::new(semantic::Control::default()),
            retrieval: Arc::new(retrieval::Control::default()),
            ocr: Arc::new(ocr::Control::default()),
            visual: Arc::new(visual_tasks::Control::default()),
            query_service:Arc::new(visual_query_service::Service::new(query)),
            region_service:Arc::new(visual_region_query::Service::default()),
            query_exit_pending:Arc::new(AtomicBool::new(false)),
        })
    }
    fn maintain_visual<T>(&self, timeout:std::time::Duration, action:impl FnOnce()->Result<T>)->Result<T>{
        self.region_service.maintain(timeout,||self.query_service.maintain(timeout,action))
    }
    fn store(&self) -> Result<std::sync::MutexGuard<'_, Store>> {
        self.store
            .lock()
            .map_err(|_| err("INTERNAL_ERROR", "资料库锁异常，请重启"))
    }
    #[cfg(windows)]
    fn external_read_command(&self, action: &str, payload: &Value) -> Result<Value> {
        let project_id = str_arg(payload, "projectId")?;
        boards::id(project_id)?;
        match action {
            "external.read.status" => self.external_pipe.status(project_id),
            "external.read.grant" => {
                let store = self.store()?;
                projects::project(&store.conn, project_id)?;
                let library_id = store.conn.query_row(
                    "SELECT value FROM library_meta WHERE key='id'", [], |row| row.get(0)
                ).map_err(sql_err)?;
                let connection = self.external_pipe.grant(self.store.clone(), library_id, project_id.to_owned())?;
                serde_json::to_value(connection).map_err(|_| err("MCP_UNAVAILABLE", "无法生成连接凭据"))
            }
            "external.read.revoke" => {
                self.external_pipe.revoke(project_id)?;
                self.external_pipe.status(project_id)
            }
            _ => Err(err("UNKNOWN_ACTION", action)),
        }
    }
    fn blocks_exit(&self) -> bool {
        self.ocr.installing.load(Ordering::SeqCst)
            || self.repair.busy.load(Ordering::SeqCst)
            || self.transfer.busy.load(Ordering::SeqCst)
            || self
                .jobs
                .lock()
                .map(|jobs| jobs.values().any(|(job, _)| !job.done))
                .unwrap_or(true)
    }
    fn start_import(&self, app: tauri::AppHandle, v: &Value) -> Result<Value> {
        if self.transfer.busy.load(Ordering::SeqCst) {
            return Err(err("TRANSFER_BUSY", "请等待当前资料包或恢复任务完成"));
        }
        let paths = string_list(v, "paths");
        if paths.is_empty() {
            return Err(err("INVALID_INPUT", "请选择文件或文件夹"));
        }
        let recursive = v["recursive"].as_bool().unwrap_or(true);
        let jid = id();
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut jobs = self
                .jobs
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "任务锁异常"))?;
            if jobs.values().any(|(j, _)| !j.done) {
                return Err(err("IMPORT_BUSY", "已有加入任务正在进行"));
            }
            jobs.clear();
            jobs.insert(
                jid.clone(),
                (
                    ImportJob {
                        id: jid.clone(),
                        ..Default::default()
                    },
                    cancel.clone(),
                ),
            );
        }
        let state = self.clone();
        let thread_id = jid.clone();
        std::thread::spawn(move || {
            let mut progress = ImportJob {
                id: thread_id.clone(),
                ..Default::default()
            };
            let root = state.store().map(|s| s.root.clone()).unwrap_or_default();
            let mut stack: Vec<(PathBuf, usize)> =
                paths.into_iter().map(|p| (PathBuf::from(p), 0)).collect();
            let mut visited = std::collections::HashSet::new();
            while let Some((path, depth)) = stack.pop() {
                if cancel.load(Ordering::Relaxed) {
                    progress.cancelled = true;
                    break;
                }
                let outcome = (|| -> Result<()> {
                    let meta =
                        std::fs::symlink_metadata(&path).map_err(|e| err("ACCESS_DENIED", e))?;
                    if fsops::is_link(&meta) || fsops::is_hidden(&meta) {
                        progress.skipped += 1;
                        return Ok(());
                    }
                    let canonical = fsops::canonical_display(&path)?;
                    if Path::new(&canonical).starts_with(&root) {
                        progress.skipped += 1;
                        return Ok(());
                    }
                    if !visited.insert(canonical.clone()) {
                        progress.skipped += 1;
                        return Ok(());
                    }
                    if meta.is_dir() {
                        if depth > 0 && !recursive {
                            progress.skipped += 1;
                            return Ok(());
                        }
                        for entry in
                            std::fs::read_dir(&canonical).map_err(|e| err("ACCESS_DENIED", e))?
                        {
                            match entry {
                                Ok(e) => stack.push((e.path(), depth + 1)),
                                Err(e) => {
                                    progress.failed += 1;
                                    if progress.errors.len() < 100 {
                                        progress.errors.push(format!("{}：{e}", path.display()));
                                        progress.failed_paths.push(canonical.clone());
                                    }
                                }
                            }
                        }
                    } else if meta.is_file() {
                        progress.discovered += 1;
                        let m = fsops::inspect(Path::new(&canonical))?;
                        let mut import_store = state.store()?;
                        let added = import_store.add_file(&m)?;
                        if added {
                            progress.added += 1;
                            {
                                let fid: String = import_store
                                    .conn
                                    .query_row(
                                        "SELECT id FROM files WHERE path=?",
                                        [&m.path],
                                        |r| r.get(0),
                                    )
                                    .map_err(sql_err)?;
                                import_store.semantic_enqueue(&fid, &thread_id)?;
                                if progress.added_ids.len() < semantic::MAX_FILES {
                                    progress.added_ids.push(fid);
                                }
                            }
                        } else {
                            progress.existing += 1;
                        }
                        progress.processed += 1;
                    } else {
                        progress.skipped += 1;
                    }
                    Ok(())
                })();
                if let Err(e) = outcome {
                    progress.failed += 1;
                    progress.processed += 1;
                    if progress.errors.len() < 100 {
                        progress.errors.push(format!("{}：{e}", path.display()));
                        progress.failed_paths.push(path.to_string_lossy().into());
                    }
                }
                if let Ok(mut jobs) = state.jobs.lock() {
                    if let Some((j, _)) = jobs.get_mut(&thread_id) {
                        *j = progress.clone();
                    }
                }
                if progress.processed % 50 == 0 {
                    let _ = app.emit("import-progress", &progress);
                }
            }
            progress.done = true;
            if let Ok(mut jobs) = state.jobs.lock() {
                if let Some((j, _)) = jobs.get_mut(&thread_id) {
                    *j = progress.clone();
                }
            }
            let _ = app.emit("import-progress", &progress);
            let _ = app.emit("library-changed", ());
        });
        Ok(json!({"id":jid}))
    }
    fn refresh_all(&self, app: tauri::AppHandle) -> Result<Value> {
        if self.refreshing.swap(true, Ordering::SeqCst) {
            return Ok(json!({"busy":true}));
        }
        let paths = match self.store().and_then(|s| s.all_paths()) {
            Ok(paths) => paths,
            Err(e) => {
                self.refreshing.store(false, Ordering::SeqCst);
                return Err(e);
            }
        };
        let state = self.clone();
        std::thread::spawn(move || {
            let mut changed = false;
            let mut last = std::time::Instant::now();
            for (i, (fid, _)) in paths.iter().enumerate() {
                if state.watch.stopped.load(Ordering::SeqCst) {
                    break;
                }
                if let Ok(mut s) = state.store() {
                    changed |= s.refresh_metadata(fid).unwrap_or(false);
                }
                if changed && last.elapsed() >= std::time::Duration::from_secs(2) {
                    let _ = app.emit("library-changed", ());
                    changed = false;
                    last = std::time::Instant::now();
                }
                if i % 32 == 31 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
            }
            state.refreshing.store(false, Ordering::SeqCst);
            if changed {
                let _ = app.emit("library-changed", ());
            }
        });
        Ok(json_ok())
    }
}

fn start_index(state: AppState, app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let writer = match state.store().and_then(|s| search::writer(&s.root)) {
            Ok(w) => w,
            Err(_) => return,
        };
        let mut last_event = std::time::Instant::now();
        let mut dirty = false;
        let mut probe_time = std::time::Instant::now();
        let mut probe_cursor = String::new();
        while !state.watch.stopped.load(Ordering::SeqCst) {
            if probe_time.elapsed().as_millis() >= 500 && !state.blocks_exit() {
                let files = state
                    .store()
                    .and_then(|s| {
                        if s.search_enabled()? {
                            s.search_probe(&probe_cursor)
                        } else {
                            Ok(vec![])
                        }
                    })
                    .unwrap_or_default();
                probe_cursor = files.last().map(|f| f.id.clone()).unwrap_or_default();
                for f in files {
                    if state.watch.stopped.load(Ordering::SeqCst) || state.blocks_exit() {
                        break;
                    }
                    if search::changed_original(&f) {
                        dirty |= state.store()
                            .and_then(|mut s| s.refresh_metadata(&f.id))
                            .unwrap_or(false);
                    }
                }
                probe_time = std::time::Instant::now();
            }
            let work = if state.blocks_exit() {
                None
            } else {
                state.store().and_then(|s| s.search_next()).ok().flatten()
            };
            if let Some(work) = work {
                let text =
                    search::read_controlled(&work, || writer.search_current(work.generation));
                let committed = match writer.search_commit(&work, text) {
                    Ok(done) => done,
                    Err(e) => {
                        if let Ok(s) = state.store() {
                            let _=s.conn.execute("UPDATE search.docs SET state='failed',error=?,updated_at=? WHERE id=? AND state='running' AND EXISTS(SELECT 1 FROM search.control WHERE generation=?)",rusqlite::params![e,now(),work.file.id,work.generation]);
                        }
                        true
                    }
                };
                dirty |= committed;
                if dirty && last_event.elapsed().as_secs() >= 2 {
                    let _ = app.emit("library-changed", ());
                    last_event = std::time::Instant::now();
                    dirty = false;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            } else {
                if dirty {
                    let _ = app.emit("library-changed", ());
                    last_event = std::time::Instant::now();
                    dirty = false;
                }
                std::thread::sleep(std::time::Duration::from_millis(1500));
            }
        }
    });
}

fn start_question_checks(state: AppState, app: tauri::AppHandle) {
    std::thread::spawn(move || {
        while !state.watch.stopped.load(Ordering::SeqCst) {
            if !state.blocks_exit() && !state.query_exit_pending.load(Ordering::SeqCst) {
                if let Ok(Some(summary)) = question_schedule::run_due(&state.store, now) {
                    let _ = app.emit("question-summaries-changed", summary);
                }
            }
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    });
}

fn start_watch(state: AppState, app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut runtimes: HashMap<String, watch::Runtime> = HashMap::new();
        let mut previous_epoch = 0;
        let mut last = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if state.watch.stopped.load(Ordering::SeqCst) {
                return;
            }
            let forced = state.watch.force.swap(false, Ordering::SeqCst);
            if !forced && now() - last < 5000 {
                continue;
            }
            let epoch = state.watch.generation.load(Ordering::SeqCst);
            if epoch != previous_epoch || forced {
                for rt in runtimes.values_mut() {
                    rt.reset();
                    rt.status.errors.clear();
                }
                previous_epoch = epoch;
            }
            let config = state.store().and_then(|s| watch::rules(&s));
            let (rules, config_version) = match config {
                Ok(v) => v,
                Err(_) => {
                    last = now();
                    continue;
                }
            };
            runtimes.retain(|id, _| rules.iter().any(|r| &r.id == id));
            let mut library_changed = false;
            for rule in rules {
                if state.watch.cancelled(epoch) {
                    break;
                }
                if runtimes.get(&rule.id).is_none_or(|rt| rt.rule != rule) {
                    if let Some(rt) = runtimes.get_mut(&rule.id) {
                        rt.rule = rule.clone();
                        rt.reset();
                        rt.status.errors.clear();
                        rt.status.missing = 0;
                    } else {
                        runtimes.insert(rule.id.clone(), watch::Runtime::new(rule.clone()));
                    }
                }
                let rt = runtimes.get_mut(&rule.id).unwrap();
                if rule.paused {
                    rt.reset();
                    rt.status.state = "paused".into();
                    state.watch.publish(rt.status.clone());
                    continue;
                }
                if state.blocks_exit() {
                    rt.status.state = "deferred".into();
                    state.watch.publish(rt.status.clone());
                    continue;
                }
                rt.status.state = "scanning".into();
                state.watch.publish(rt.status.clone());
                let app_root = match state.store() {
                    Ok(s) => s.root.clone(),
                    Err(_) => continue,
                };
                let result = watch::scan(&rule, &app_root, || state.watch.cancelled(epoch));
                if state.watch.cancelled(epoch) {
                    break;
                }
                let known = match state.store().and_then(|s| watch::known(&s, &rule)) {
                    Ok(k) => k,
                    Err(e) => {
                        rt.status.state = "error".into();
                        rt.status.errors = vec![e];
                        state.watch.publish(rt.status.clone());
                        continue;
                    }
                };
                let scan = match result {
                    Ok(scan) => scan,
                    Err(e) => {
                        rt.reset();
                        rt.status.state = if e.starts_with("WATCH_OFFLINE:") {
                            "offline"
                        } else {
                            "error"
                        }
                        .into();
                        rt.status.errors = vec![e.clone()];
                        rt.status.last_scan = now();
                        if e.starts_with("WATCH_OFFLINE:") {
                            for k in known
                                .iter()
                                .filter(|k| {
                                    !k.removed
                                        && !matches!(k.status.as_str(), "missing" | "offline")
                                })
                                .take(64)
                            {
                                let Ok(_gate) = state.watch.gate.lock() else {
                                    break;
                                };
                                if state.watch.cancelled(epoch) || state.blocks_exit() {
                                    break;
                                }
                                if let Ok(mut s) = state.store() {
                                    if watch::rules(&s).is_ok_and(|(_, v)| v == config_version) {
                                        library_changed |=
                                            watch::refresh_missing(&mut s, k).unwrap_or(false);
                                    }
                                }
                            }
                        }
                        state.watch.publish(rt.status.clone());
                        continue;
                    }
                };
                let ready = rt.observe(&scan, &known, now());
                let mut deferred = false;
                for entry in ready {
                    {
                        let Ok(_gate) = state.watch.gate.lock() else {
                            break;
                        };
                        if state.watch.cancelled(epoch) || state.blocks_exit() {
                            deferred = true;
                            break;
                        }
                        let Ok(mut s) = state.store() else { break };
                        if !watch::rules(&s).is_ok_and(|(_, v)| v == config_version) {
                            break;
                        }
                        match watch::apply_file(&mut s, &rule, &entry) {
                            Ok(applied) => {
                                match applied {
                                    watch::Applied::Added => {
                                        rt.status.added += 1;
                                        library_changed = true;
                                    }
                                    watch::Applied::Moved => {
                                        rt.status.moved += 1;
                                        library_changed = true;
                                    }
                                    watch::Applied::Changed => {
                                        rt.status.changed += 1;
                                        library_changed = true;
                                    }
                                    watch::Applied::Skipped => rt.status.skipped += 1,
                                    watch::Applied::Unchanged => (),
                                }
                                rt.done(&entry.path);
                            }
                            Err(e) => {
                                library_changed |= e.starts_with("FILE_REPLACED:");
                                if !e.starts_with("FILE_CHANGED:") && !rt.status.errors.contains(&e)
                                {
                                    rt.status.errors.push(e.clone());
                                    if rt.status.errors.len() > 5 {
                                        rt.status.errors.remove(0);
                                    }
                                }
                                if e.starts_with("WATCH_NEEDS_REPAIR:")
                                    || e.starts_with("WATCH_AMBIGUOUS:")
                                    || e.starts_with("FILE_REPLACED:")
                                {
                                    rt.done(&entry.path);
                                }
                            }
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                if !scan.incomplete && !state.watch.cancelled(epoch) {
                    let known = state
                        .store()
                        .and_then(|s| watch::known(&s, &rule))
                        .unwrap_or(known);
                    let present: std::collections::HashSet<_> =
                        scan.entries.iter().map(|e| &e.path).collect();
                    let missing: Vec<_> = known
                        .iter()
                        .filter(|k| !k.removed && !present.contains(&k.path))
                        .collect();
                    rt.status.missing = missing.len();
                    for i in 0..missing.len().min(64) {
                        let k = missing[(rt.missing_cursor + i) % missing.len()];
                        if k.status == "missing" {
                            continue;
                        }
                        let Ok(_gate) = state.watch.gate.lock() else {
                            break;
                        };
                        if state.watch.cancelled(epoch) || state.blocks_exit() {
                            deferred = true;
                            break;
                        }
                        if let Ok(mut s) = state.store() {
                            if watch::rules(&s).is_ok_and(|(_, v)| v == config_version) {
                                library_changed |=
                                    watch::refresh_missing(&mut s, k).unwrap_or(false);
                            }
                        }
                    }
                    if !missing.is_empty() {
                        rt.missing_cursor = (rt.missing_cursor + 64) % missing.len();
                    }
                }
                if scan.incomplete
                    && !rt
                        .status
                        .errors
                        .iter()
                        .any(|e| e == "部分目录不可读、隐藏或超深度，未据此判定文件缺失")
                {
                    rt.status
                        .errors
                        .push("部分目录不可读、隐藏或超深度，未据此判定文件缺失".into());
                }
                rt.status.state = if deferred {
                    "deferred"
                } else if !rt.status.errors.is_empty() {
                    "warning"
                } else if rt.status.pending > 0 {
                    "waiting"
                } else {
                    "watching"
                }
                .into();
                rt.status.last_scan = now();
                state.watch.publish(rt.status.clone());
            }
            if library_changed {
                let _ = app.emit("library-changed", ());
            }
            last = now();
        }
    });
}

fn semantic_selection(v: &Value) -> Result<Option<Vec<String>>> {
    let Some(raw) = v.get("ids") else {
        return Ok(None);
    };
    let mut ids: Vec<String> = serde_json::from_value(raw.clone())
        .map_err(|_| err("INVALID_INPUT", "语义文件范围无效"))?;
    if ids.is_empty()
        || ids.len() > semantic::MAX_FILES
        || ids.iter().any(|id| id.is_empty() || id.len() > 200)
    {
        return Err(err("INVALID_INPUT", "单次文件选择范围为 1～2000 个文件"));
    }
    ids.sort();
    ids.dedup();
    Ok(Some(ids))
}
fn semantic_preview(state:&AppState,v:&Value)->Result<(Value,Vec<semantic::Work>,semantic::Config)> {
    let root=state.store()?.root.clone();
    let ids=semantic_selection(v)?;
    semantic::planner(&root)?.semantic_plan_mode(ids.as_deref(),v["mode"].as_str().unwrap_or("update"))
}
fn semantic_build(state: &AppState, app: &tauri::AppHandle, v: &Value) -> Result<Value> {
    let (p,w,c)=semantic_preview(state,v)?;
    let (preview, work, config, generation, key, epoch) = {
        let store = state.store()?;
        if store.semantic_config()?!=c || p["libraryFingerprint"]!=json!(crate::embedding_store::hash(&store.root.to_string_lossy())) || w.iter().any(|item|store.semantic_stamp_for(&item.id).ok().flatten().as_ref()!=Some(&item.stamp)) {
            return Err(err("SEMANTIC_STALE","资料库或正文修订已变化，请重新预览"));
        }
        if p["fingerprint"].as_str() != v["fingerprint"].as_str() {
            return Err(err("SEMANTIC_STALE", "发送范围已变化，请重新预览"));
        }
        if state.semantic.busy.swap(true, Ordering::SeqCst) {
            return Err(err("SEMANTIC_BUSY", "请等待当前请求结束"));
        }
        let init = (|| {
            store.conn.execute_batch("SAVEPOINT semantic_start").map_err(sql_err)?;
            let k = ai::read_secret(&store.root, "semantic-key.dpapi")?;
            let g = store.semantic_begin()?;
            store.conn.execute("INSERT INTO semantic.runs(generation,model_key,plan,state) VALUES(?,?,?,'running')",rusqlite::params![g,c.stamp(),p.to_string()]).map_err(sql_err)?;
            store.conn.execute("DELETE FROM semantic.runs WHERE generation NOT IN (SELECT generation FROM semantic.runs ORDER BY generation DESC LIMIT 8)",[]).map_err(sql_err)?;
            store.conn.execute("DELETE FROM semantic.run_files WHERE generation NOT IN (SELECT generation FROM semantic.runs)",[]).map_err(sql_err)?;
            for item in &w {
                store.conn.execute("INSERT INTO semantic.run_files VALUES(?,?,?,?,?,?,?,?, 'waiting')",rusqlite::params![g,item.id,item.revision,item.identity,item.body_hash,item.stamp,item.samples.len() as i64,item.cached_vectors.iter().filter(|v|v.is_some()).count() as i64]).map_err(sql_err)?;
                if item.force && !item.resume {store.conn.execute("DELETE FROM semantic.staged WHERE file_id=? AND model_key=?",rusqlite::params![item.id,c.stamp()]).map_err(sql_err)?;}
                store.semantic_enqueue(&item.id, &format!("task-{g}"))?;
                store.semantic_queue_state(&item.id, "waiting", "")?;
            }
            if crate::embedding_store::payload_bytes(&store.conn)?>semantic::CACHE_BUDGET {return Err(err("SEMANTIC_LIMIT","任务记录与向量缓存达到 32 MiB，请清理或缩小范围"));}
            store.conn.execute_batch("RELEASE semantic_start").map_err(sql_err)?;
            Ok((g, k))
        })();
        let (g, k) = match init {
            Ok(x) => x,
            Err(e) => {
                let _=store.conn.execute_batch("ROLLBACK TO semantic_start; RELEASE semantic_start");
                state.semantic.busy.store(false, Ordering::SeqCst);
                return Err(e);
            }
        };
        state.semantic.epoch.fetch_add(1, Ordering::SeqCst);
        (p, w, c, g, k, state.semantic.epoch.load(Ordering::SeqCst))
    };
    let state = state.clone();
    let app = app.clone();
    let planned_partial=preview["coverage"]["partial"].as_bool().unwrap_or(false);
    std::thread::spawn(move || {
        let mut stopped = false;
        let mut error = String::new();
        let mut partial=planned_partial;
        for mut w in work {
            if state.semantic.epoch.load(Ordering::SeqCst) != epoch
                || state.watch.stopped.load(Ordering::SeqCst)
            {
                stopped = true;
                break;
            }
            let ready = (|| {
                let s = state.store()?;
                if !s.semantic_file_current(&w.id)? {
                    return Err(err(
                        "SEMANTIC_STALE",
                        "源文件已变化，请刷新状态并等待正文重新索引",
                    ));
                }
                s.semantic_queue_state(&w.id, "running", "")?;
                s.semantic_prepare_reuse(&mut w, &config)?;
                Ok(())
            })();
            if let Err(e) = ready {
                if let Ok(s) = state.store() {
                    let _ = s.semantic_queue_state(&w.id, "failed", &e);
                }
                error = e;
                break;
            }
            if state.semantic.epoch.load(Ordering::SeqCst) != epoch {
                stopped = true;
                break;
            }
            let inputs=w.inputs();
            let mut batch_error=None;
            for batch in inputs.chunks(config.batch_size) {
                if state.semantic.epoch.load(Ordering::SeqCst)!=epoch {stopped=true;break;}
                let reserved=state.store().and_then(|s|s.semantic_reserve_batch(&w,&config,generation,batch));
                match reserved {Ok(true)=>{},Ok(false)=>{stopped=true;break;},Err(e)=>{batch_error=Some(e);break;}}
                let fresh=semantic::embed(&config,&key,batch);
                if state.semantic.epoch.load(Ordering::SeqCst)!=epoch {stopped=true;break;}
                let checkpoint=fresh.and_then(|v|{
                    if state.store()?.semantic_checkpoint(&w,&config,generation,batch,&v)? {
                        w.accept(batch,&v)?;Ok(true)
                    }else{Ok(false)}
                });
                match checkpoint {Ok(true)=>{},Ok(false)=>{stopped=true;break;},Err(e)=>{batch_error=Some(e);break;}}
                let _=app.emit("library-changed",json_ok());
            }
            if stopped {break;}
            if let Some(e)=batch_error {
                if let Ok(s)=state.store(){let _=s.semantic_queue_state(&w.id,"failed",&e);}
                error=e;break;
            }
            if w.cached_vectors.iter().any(Option::is_none) {
                partial=true;
                if let Ok(s)=state.store(){let _=s.semantic_queue_state(&w.id,"partial","");}
                continue;
            }
            let result=w.complete(&[],&[]).and_then(|v|state.store()?.semantic_commit(&w,&config,generation,&v));
            match result {
                Ok(true) => {
                    if let Ok(s) = state.store() {
                        let _ = s.semantic_queue_state(&w.id, "done", "");
                    }
                    let _ = app.emit("library-changed", json_ok());
                }
                Ok(false) => {
                    stopped = true;
                    break;
                }
                Err(e) => {
                    if let Ok(s) = state.store() {
                        let _ = s.semantic_queue_state(&w.id, "failed", &e);
                    }
                    error = e;
                    break;
                }
            }
        }
        if let Ok(s) = state.store() {
            let status = if !error.is_empty() {
                "failed"
            } else if stopped {
                "interrupted"
            } else if partial {
                "partial"
            } else {
                "completed"
            };
            let _=s.conn.execute("UPDATE semantic.runs SET state=?,error=? WHERE generation=? AND state='running'",rusqlite::params![status,error,generation]);
            let _=s.conn.execute("UPDATE semantic.queue SET state='interrupted' WHERE state IN ('running','waiting')",[]);
            let _=s.conn.execute("UPDATE semantic.control SET state=?,failed=failed+?,error=? WHERE id=1 AND generation=?",rusqlite::params![status,if error.is_empty(){0}else{1},error,generation]);
        }
        state.semantic.busy.store(false, Ordering::SeqCst);
        let _ = app.emit("library-changed", json_ok());
    });
    Ok(preview)
}
fn dispatch(state: &AppState, app: &tauri::AppHandle, action: &str, v: &Value) -> Result<Value> {
    match action {
        "reader.cache.status" => state.reader_cache.status(),
        "reader.preload" => {
            let (f,root)={
                let mut s=state.store()?;
                if !reader_cache::enabled(&s)? {return Ok(json!({"ready":false,"reason":"disabled"}));}
                let id=str_arg(v,"id")?;
                // Exclude remote/unsupported sources using DB metadata before any filesystem probe.
                if reader_cache::preload_action(&s.file(id)?).is_none() {
                    return Ok(json!({"ready":false,"reason":"unsupported-or-budget"}));
                }
                let f=s.refresh_file(id)?;
                if v["revision"].as_str()!=Some(&f.revision) || v["identity"].as_str()!=Some(&f.identity) {
                    return Ok(json!({"ready":false,"reason":"changed"}));
                }
                (f,s.root.clone())
            };
            state.reader_cache.preload(&root,&f)
        },
        "semantic.status" => state.store()?.semantic_status(),
        "semantic.settings.save" => {
            let s = state.store()?;
            let result = s.semantic_save(v)?;
            state.semantic.invalidate();
            state.retrieval.clear();
            Ok(result)
        }
        "semantic.test" => {
            let (config, key) = {
                let store = state.store()?;
                (
                    store.semantic_config()?,
                    ai::read_secret(&store.root, "semantic-key.dpapi")?,
                )
            };
            semantic::connection_test(&config, &key)
        }
        "semantic.queue" => state.store()?.semantic_queue(),
        "semantic.queue.remove" => {
            let ids = semantic_selection(v)?.ok_or_else(|| err("INVALID_INPUT", "请选择文件"))?;
            state.store()?.semantic_queue_remove(&ids)
        }
        "semantic.plan" => Ok(semantic_preview(state,v)?.0),
        "semantic.build" => semantic_build(state, app, v),
        "semantic.cancel" => {
            state.semantic.invalidate();
            state.retrieval.clear();
            let s = state.store()?;
            s.conn.execute_batch("UPDATE semantic.runs SET state='cancelled' WHERE state='running';UPDATE semantic.queue SET state='cancelled' WHERE state IN ('running','waiting');UPDATE semantic.control SET generation=generation+1,state='cancelled' WHERE id=1;").map_err(sql_err)?;
            s.semantic_status()
        }
        "semantic.clear" => {
            state.semantic.invalidate();
            state.retrieval.clear();
            state.store()?.semantic_clear()
        }
        "filters.preview" if v.get("parser").is_some() => state.store()?.parsed_query_preview(v),
        "filters.preview" => state.store()?.natural_preview(v),
        "search.plan" if v.get("query").is_some() => query_plan::preview(v),
        "search.plan" => Ok(state.store()?.parsed_query_preview(v)?["plan"].clone()),
        "content.anchor.resolve" | "content.anchor.create" => state.store()?.anchor_api(action, v),
        "search.execute" => execute_search(state, v),
        "search.cancel" => {
            state.retrieval.clear();
            Ok(json_ok())
        }
        "semantic.search" => {
            let text = str_arg(v, "text")?.trim();
            if text.is_empty() || text.chars().count() > 256 {
                return Err(err("SEMANTIC_QUERY", "请输入 1～256 字符的查询"));
            }
            if v.get("query").is_none() {
                let (c, key, stamp, epoch, search_epoch) = {
                    let s = state.store()?;
                    let c = s.semantic_config()?;
                    if !c.enabled { return Err(err("SEMANTIC_DISABLED", "请在偏好设置启用语义检索")); }
                    if s.semantic_ready(&c)? == 0 { return Err(err("SEMANTIC_EMPTY", "请先手动建立语义索引")); }
                    (c, ai::read_secret(&s.root, "semantic-key.dpapi")?, retrieval::data_stamp(&s)?, state.semantic.epoch.load(Ordering::SeqCst), state.retrieval.epoch.load(Ordering::SeqCst))
                };
                let vectors = semantic::embed(&c, &key, &[text.into()])?;
                let s = state.store()?;
                if stamp != retrieval::data_stamp(&s)? || c != s.semantic_config()? || epoch != state.semantic.epoch.load(Ordering::SeqCst) || search_epoch != state.retrieval.epoch.load(Ordering::SeqCst) {
                    return Err(err("SEMANTIC_STALE", "设置或索引已变化，请重试"));
                }
                let count = s.semantic_rank(&c, &vectors[0])?.len();
                let token = state.retrieval.remember_pending(&s, &c, text, vectors[0].clone())?;
                return Ok(json!({"session":token,"count":count,"model":c.model}));
            }
            let mut q: Query = match v.get("query") {
                Some(query) => serde_json::from_value(query.clone()).map_err(|e| err("INVALID_INPUT", e))?,
                None => Query { search_mode: "unified".into(), sort: "relevance".into(), limit: 100, ..Query::default() },
            };
            q.text = text.into();
            q.semantic_session.clear();
            let result = execute_search(state, &json!({"query":q,"retrieval":"supplement"}))?;
            if result["session"].as_str().unwrap_or("").is_empty() {
                return Err(err("SEMANTIC_UNAVAILABLE", result["searchWarning"].as_str().unwrap_or("智能补充不可用，本地查询仍可使用")));
            }
            Ok(json!({"session":result["session"],"count":result["total"],"model":result["model"]}))
        }
        "ai.settings" => state.store()?.ai_settings(),
        "ai.settings.save" => {
            let mut store = state.store()?;
            let result = store.save_ai_settings(v)?;
            state.ai_generation.fetch_add(1, Ordering::SeqCst);
            Ok(result)
        }
        "ai.test" => {
            let (config, key) = {
                let s = state.store()?;
                (s.ai_config()?, ai::read_key(&s.root)?)
            };
            ai::test_connection(config, &key)
        }
        "ai.enqueue" => {
            let store = state.store()?;
            if !store.ai_config()?.enabled {
                return Err(err(
                    "AI_NOT_ENABLED",
                    "请先在偏好设置配置并启用 AI 自动标注",
                ));
            }
            store.queue_ai(&string_list(v, "ids"))?;
            Ok(json_ok())
        }
        "ai.retry_failed" => {
            let store = state.store()?;
            store.retry_failed_ai()
        }
        "ai.review.list" => state.store()?.ai_review_list(v),
        "ai.review.history" => state.store()?.ai_review_history(),
        "ai.review.preview" => state.store()?.ai_review_preview(v),
        "ai.review.commit" => state.store()?.ai_review_commit(v),
        "watch.list" => {
            let store = state.store()?;
            state.watch.list(&store)
        }
        "watch.save" | "watch.pause" | "watch.remove" => {
            let _gate = state
                .watch
                .gate
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "监听锁异常"))?;
            let store = state.store()?;
            watch::change(&store, action, v)?;
            state.watch.invalidate();
            state.watch.list(&store)
        }
        "watch.scan" => {
            let _gate = state
                .watch
                .gate
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "监听锁异常"))?;
            let store = state.store()?;
            let (rules, _) = watch::rules(&store)?;
            if !rules.iter().any(|r| !r.paused) {
                return Err(err("WATCH_PAUSED", "请先恢复至少一个监听目录"));
            }
            state.watch.invalidate();
            Ok(json_ok())
        }
        "visual.cache.status" => visual_index::cache_status(&state.store()?.root),
        "visual.status" => {let mut value=visual_capability::status(&state.store()?.root);value["queryService"]=state.query_service.status();value["runner"]=visual_runner_install::status(&state.store()?.root);Ok(value)},
        "visual.verify" => { let root=state.store()?.root.clone();visual_capability::verify(&root) },
        "visual.install" => state.region_service.maintain(std::time::Duration::from_secs(15),|| {
            let _gate=state.ocr.gate.lock().map_err(|_|err("VISUAL_BUSY","能力安装锁异常"))?;
            if state.visual.busy.load(Ordering::SeqCst) || state.ocr.busy.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请先暂停并等待离线任务退出"));}
            let root=state.store()?.root.clone();let path=Path::new(str_arg(v,"path")?);
            state.ocr.installing.store(true,Ordering::SeqCst);
            let result=state.query_service.maintain(std::time::Duration::from_secs(15),||visual_capability::install(&root,path));
            state.ocr.installing.store(false,Ordering::SeqCst);result
        }),
        "visual.runner.install" => state.region_service.maintain(std::time::Duration::from_secs(15),|| {
            let _gate=state.ocr.gate.lock().map_err(|_|err("VISUAL_BUSY","安装锁异常"))?;
            if state.visual.busy.load(Ordering::SeqCst)||state.ocr.busy.load(Ordering::SeqCst)||state.transfer.busy.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待后台任务完成"));}
            let root=state.store()?.root.clone();let path=Path::new(str_arg(v,"path")?);
            state.query_service.maintain(std::time::Duration::from_secs(15),||visual_runner_install::install(&root,path))
        }),
        "visual.query.session.enable" => {
            let _gate=state.ocr.gate.lock().map_err(|_|err("VISUAL_BUSY","启用锁异常"))?;
            if state.visual.busy.load(Ordering::SeqCst)||state.ocr.busy.load(Ordering::SeqCst)||state.transfer.busy.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待后台任务完成"));}
            state.query_service.enable(&state.store)?;Ok(json_ok())
        },
        "visual.query.session.disable" => state.maintain_visual(std::time::Duration::from_secs(15),|| {
            let root={let store=state.store()?;store.validate()?;store.root.clone()};
            if visual_capability::status(&root)["installed"]==true {visual_capability::verify(&root)?;}
            Ok(json_ok())
        }),
        "visual.query.page" => state.query_service.page_shared(state.store.clone(),v),
        "visual.query.cancel" => {state.query_service.cancel();Ok(json_ok())},
        "visual.query" => {let _gate=state.ocr.gate.try_lock().map_err(|_|err("VISUAL_BUSY","能力安装或任务启动中"))?;if state.visual.busy.load(Ordering::SeqCst)||state.transfer.busy.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待索引或资料交接完成"));}state.query_service.run(state.store.clone(),v)},
        "visual.regions.status" => Ok(state.region_service.status()),
        "visual.regions.cancel" => {state.region_service.cancel();Ok(json_ok())},
        "visual.regions.resolve" => state.region_service.resolve(&*state.store()?,v),
        "visual.regions.query" => {
            let _gate=state.ocr.gate.try_lock().map_err(|_|err("VISUAL_BUSY","能力安装或任务启动中"))?;
            if state.visual.busy.load(Ordering::SeqCst)||state.ocr.busy.load(Ordering::SeqCst)||state.transfer.busy.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待后台任务完成"));}
            state.region_service.query(state.store.clone(),v)
        },
        "visual.coverage" => visual_coverage::inspect(&*state.store()?,v),
        "visual.batch.start" => {
            let _gate=state.ocr.gate.lock().map_err(|_|err("VISUAL_BUSY","任务锁异常"))?;
            if state.transfer.busy.load(Ordering::SeqCst) || state.ocr.installing.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待资料交接或能力安装完成"));}
            let scope={let s=state.store()?;visual_scope::prepare(&s,v)?};
            let ids=scope["files"].as_array().unwrap().iter().map(|f|f["fileId"].as_str().unwrap().to_owned()).collect();
            visual_tasks::start_many(state.store.clone(),state.visual.clone(),ids)
        },
        "visual.task.status" => state.visual.status(),
        "visual.task.pause" => state.visual.stop(true),
        "visual.task.cancel" => state.visual.stop(false),
        "visual.task.start" => {let _gate=state.ocr.gate.lock().map_err(|_|err("VISUAL_BUSY","任务锁异常"))?;if state.transfer.busy.load(Ordering::SeqCst) || state.ocr.installing.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待资料交接或能力安装完成"));}visual_tasks::start(state.store.clone(),state.visual.clone(),str_arg(v,"id")?.to_owned())},
        "visual.task.resume" => {let _gate=state.ocr.gate.lock().map_err(|_|err("VISUAL_BUSY","任务锁异常"))?;if state.transfer.busy.load(Ordering::SeqCst) || state.ocr.installing.load(Ordering::SeqCst){return Err(err("VISUAL_BUSY","请等待资料交接或能力安装完成"));}visual_tasks::resume(state.store.clone(),state.visual.clone())},
        "visual.scope" => visual_scope::prepare(&*state.store()?,v),
        "index.status" => state.store()?.search_status(),
        "index.control" => state.store()?.search_control(str_arg(v, "action")?),
        "tasks.status" => {
            let import = state
                .jobs
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "任务锁异常"))?
                .values()
                .next()
                .map(|(job, _)| job.clone());
            let (ai, watch) = {
                let s = state.store()?;
                (s.ai_summary()?, state.watch.list(&s)?)
            };
            let index = state.store()?.search_status()?;
            Ok(
                json!({"transfer":state.transfer.status(),"import":import,"ai":ai,"watch":watch,"index":index}),
            )
        }
        "capture.extension.open" => {
            if capture_browser::Browser::parse(&v["browser"])? != capture_browser::Browser::Edge {
                return Err(err("INVALID_INPUT", "Chrome 商店版暂未发布，请使用本版本的开发者安装说明"));
            }
            if std::env::var_os("SHIQIAN_QA_BRIDGE_NO_REGISTRY").is_some() {
                std::fs::write(state.store()?.root.join("qa-store-open.json"), json!({"url":capture_browser::EDGE_STORE_URL}).to_string()).map_err(|e|err("OPEN_FAILED",e))?;
            } else {
                open::that(capture_browser::EDGE_STORE_URL).map_err(|e| err("OPEN_FAILED",e))?;
            }
            Ok(json!({"url":capture_browser::EDGE_STORE_URL}))
        }
        "capture.bridge.status" => capture_bridge::status(&*state.store()?, capture_browser::Browser::parse(&v["browser"])?),
        "capture.bridge.register" => capture_bridge::register(&*state.store()?, capture_browser::Browser::parse(&v["browser"])?),
        "capture.bridge.unregister" => capture_bridge::unregister(&*state.store()?, capture_browser::Browser::parse(&v["browser"])?),
        "capture.bridge.disable" => {
            state
                .store()?
                .conn
                .execute("DELETE FROM settings WHERE key='browserCaptureEnabled'", [])
                .map_err(sql_err)?;
            Ok(json_ok())
        }
        "capture.create" => {
            if state.blocks_exit() {
                return Err(err("TRANSFER_BUSY", "请等待资料交接完成"));
            }
            state.store()?.capture(v)
        }
        "capture.sites" => state.store()?.capture_sites(),
        "capture.reading.save" => {
            if state.blocks_exit() { return Err(err("TRANSFER_BUSY", "请等待资料交接完成")); }
            state.store()?.update_web_reading(v)
        }
        "support.status" => state.store()?.support_snapshot(),
        "diagnostics.sqlite" => state.store()?.sqlite_diagnostics(),
        "diagnostics.preview" | "diagnostics.export" => {
            let snapshot = state.store()?.diagnostic_snapshot()?;
            let text = support::diagnostic_report(&snapshot, &state.transfer.status());
            if action == "diagnostics.export" {
                support::export_report(Path::new(str_arg(v, "path")?), &text)
            } else {
                Ok(json!({"text":text}))
            }
        }
        "recovery.dismiss" => {
            let mut store = state.store()?;
            store
                .conn
                .execute("DELETE FROM settings WHERE key='recoveryNotice'", [])
                .map_err(sql_err)?;
            store.recovery_notice.clear();
            Ok(json_ok())
        }
        "ai.cancel" => {
            let store = state.store()?;
            if v.get("ids").is_some() {
                return store.cancel_ai_files(&string_list(v, "ids"));
            }
            state.ai_generation.fetch_add(1, Ordering::SeqCst);
            store.conn.execute("UPDATE ai_jobs SET status='cancelled',error='已取消，可重新识别' WHERE status IN ('queued','running')",[]).map_err(sql_err)?;
            Ok(json_ok())
        }
        "ai.confirm" => state.store()?.confirm_ai(v),
        "folders.apply" => state.store()?.fill_folder_tags(),
        "floating.open" => floating::open(app, state),
        "floating.close" => floating::close(app, state),
        "floating.presets" => state.store()?.floating_presets(),
        "floating.save" => state.store()?.save_floating_presets(&string_list(v, "ids")),
        "floating.state" => floating::options(app),
        "floating.visibility" => Ok(floating::visibility(app)),
        "floating.resize" => floating::resize(
            app,
            state,
            v["collapsed"]
                .as_bool()
                .ok_or_else(|| err("INVALID_INPUT", "缺少收起状态"))?,
        ),
        "floating.topmost" => floating::topmost(
            app,
            state,
            v["value"]
                .as_bool()
                .ok_or_else(|| err("INVALID_INPUT", "缺少置顶状态"))?,
        ),
        "theme.sync" => floating::sync_theme(app, str_arg(v, "theme")?),
        "floating.drag" => floating::start_drag(app, state, str_arg(v, "tagId")?, v["accent"].as_str()),
        "floating.cancel" => {
            state.drag_cancel.store(true, Ordering::Relaxed);
            Ok(json_ok())
        }
        "annotation.apply" => {
            let result = state.store()?.annotate(v);
            floating::finish(app, result.clone());
            result
        }
        "annotation.reject" => {
            floating::finish(app, Err(err("DROP_TARGET", "请把标签放到具体文件卡片上")));
            Ok(json_ok())
        }
        "desktop.status" => desktop::status(app),
        "desktop.shortcut.save" => desktop::save_shortcut(app, state, str_arg(v,"shortcut")?),
        "desktop.background" => desktop::background(app),
        "main.show" => floating::main_show(app),
        "main.close" => {
            if state.transfer.busy.load(Ordering::SeqCst) {
                return Err(err("TRANSFER_BUSY", "后台任务尚未完成，请等待或取消后退出"));
            }
            if state.blocks_exit() {
                return Err(err("IMPORT_BUSY", "加入任务尚未停止，请等待清理完成后退出"));
            }
            floating::save_geometry(app, state);
            // Closing the workspace exits the application, including a visible
            // or hidden palette. Minimize keeps the floating workflow available.
            app.exit(0);
            Ok(json_ok())
        }
        "import" => state.start_import(app.clone(), v),
        "import.status" => {
            let jobs = state
                .jobs
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "任务锁异常"))?;
            Ok(json!(jobs.values().next().map(|(j, _)| j.clone())))
        }
        "import.cancel" => {
            if let Ok(jobs) = state.jobs.lock() {
                for (_, cancel) in jobs.values() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            Ok(json_ok())
        }
        "refresh" => state.refresh_all(app.clone()),
        "text.document" | "preview" | "pdf.document" | "html.document" | "office.document"
        | "office.summary" => {
            let (f, root) = {
                let mut s = state.store()?;
                let f = s.refresh_file(str_arg(v, "id")?)?;
                (f, s.root.clone())
            };
            state.reader_cache.read(&root,&f,action,v)
        }
        a if a.starts_with("browser.") => web_browser::dispatch(app,state,a,v),
        "office.engines" => { let root=state.store()?.root.clone(); office_layout::detect(&root) },
        "office.component" => { open::that("https://www.libreoffice.org/download/download-libreoffice/").map_err(|e|err("OPEN_FAILED",e))?; Ok(json_ok()) },
        "office.normalized" => {
            let (f,root)={let mut s=state.store()?;(s.refresh_file(str_arg(v,"id")?)?,s.root.clone())};
            office_layout::normalized(&root,&f,str_arg(v,"engine")?,v["sheet"].as_u64().unwrap_or(0) as usize)
        },
        "office.layout" => {
            let (f,root)={let mut s=state.store()?; (s.refresh_file(str_arg(v,"id")?)?,s.root.clone())};
            office_layout::document(&root,&f,str_arg(v,"engine")?)
        },
        "text.save" => state.store()?.save_markdown(v),
        "preview.cache" => {
            let s = state.store()?;
            let f = s.file(str_arg(v, "id")?)?;
            if v["revision"].as_str() != Some(&f.revision) {
                return Err(err("FILE_CHANGED", "文件版本已变化"));
            }
            fsops::store_pdf_preview(
                &s.root,
                &f,
                v["large"].as_bool().unwrap_or(false),
                str_arg(v, "data")?,
            )
        }
        "capture.source.open" => {
            let f = state.store()?.file(str_arg(v, "id")?)?;
            let source = f
                .web_source
                .ok_or_else(|| err("INVALID_FILE", "资料没有网页来源"))?;
            let url = crate::capture::checked_url(&source.url)?;
            open::that(url).map_err(|e| err("OPEN_FAILED", e))?;
            Ok(json_ok())
        }
        "files.open" | "files.reveal" => {
            let f = state.store()?.refresh_file(str_arg(v, "id")?)?;
            if action == "files.reveal" {
                fsops::reveal(&f.path)?;
            } else {
                if f.status != "available" {
                    return Err(err("FILE_UNAVAILABLE", f.error));
                }
                let target = f
                    .web_source
                    .as_ref()
                    .filter(|s| s.kind != "web_image")
                    .map(|s| s.url.as_str())
                    .unwrap_or(&f.path);
                open::that(target).map_err(|e| err("OPEN_FAILED", e))?;
                state.store()?.memory_open_original(&f.id)?;
            }
            Ok(json_ok())
        }
        "data.reveal" => {
            open::that(state.store()?.root.clone()).map_err(|e| err("OPEN_FAILED", e))?;
            Ok(json_ok())
        }
        "package.status" => Ok(state.transfer.status()),
        "package.cancel" => {
            if state.transfer.status()["task"]["kind"] == "backup.restore" {
                return Err(err("TRANSFER_BUSY", "恢复已开始，请等待完成"));
            }
            state.transfer.cancel.store(true, Ordering::SeqCst);
            Ok(json_ok())
        }
        "package.plan" => Ok(state.store()?.transfer_plan(v)?.info),
        "package.inspect" => state.transfer.run_named("package.inspect", || {
            let store = state.store()?;
            transfer::preview_in_library(Path::new(str_arg(v, "path")?), &state.transfer, &store)
        }),
        "package.export" => state.transfer.run_named("package.export", || {
            let plan = state.store()?.transfer_plan(v)?;
            transfer::export(
                plan,
                Path::new(str_arg(v, "path")?),
                str_arg(v, "fingerprint")?,
                &state.transfer,
            )
        }),
        "package.import" => state.transfer.run_named("package.import", || {
            if state
                .jobs
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "任务锁异常"))?
                .values()
                .any(|(j, _)| !j.done)
            {
                return Err(err("IMPORT_BUSY", "请先等待文件加入任务完成"));
            }
            transfer::import_shared(
                &state.store,
                Path::new(str_arg(v, "path")?),
                Path::new(str_arg(v, "destination")?),
                str_arg(v, "fingerprint")?,
                &state.transfer,
            )
        }),
        "backup.inspect" => {
            let root = state.store()?.root.clone();
            Ok(backup::inspect_backup(Path::new(str_arg(v, "path")?), &root)?.info)
        }
        "bootstrap" => state.store()?.bootstrap(),
        "query" => {
            let q: Query =
                serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
            if q.search_mode == "semantic"
                || (q.search_mode == "unified" && !q.semantic_session.is_empty())
            {
                let store = state.store()?;
                let resolved = if q.semantic_session.starts_with("search:") {
                    state.retrieval.resolve(&store, &q)
                } else {
                    state.semantic.resolve(&store, &q)
                };
                match resolved {
                    Err(e)
                        if q.search_mode == "unified"
                            && (e.starts_with("SEMANTIC_EXPIRED:")
                                || e.starts_with("SEMANTIC_DISABLED:")) =>
                    {
                        let mut local = store.query(&q)?;
                        local["searchWarning"] = json!(
                            "智能补充已过期或关闭，已保留本地搜索结果；需要时重新发送智能补充"
                        );
                        Ok(local)
                    }
                    result => result,
                }
            } else {
                state.store()?.query(&q)
            }
        }
        "file" => Ok(json!(state.store()?.file(str_arg(v, "id")?)?)),
        "tags.export" => {
            let plan = state.store()?.tag_export_plan(str_arg(v, "id")?)?;
            tag_export::export(plan, Path::new(str_arg(v, "destination")?))
        }
        "export.reveal" => {
            let path = Path::new(str_arg(v, "path")?);
            if !path.is_dir() {
                return Err(err("EXPORT_DESTINATION", "导出文件夹已不存在"));
            }
            open::that(path).map_err(|e| err("OPEN_FAILED", e))?;
            Ok(json_ok())
        }
        "tag-groups.get" => Ok(json!(state.store()?.tag_groups()?)),
        "tag-groups.update" => state.store()?.tag_groups_update(v),
        "tag.color" => state.store()?.tag_color(v),
        "tag.create" => Ok(json!(state
            .store()?
            .create_workspace_tag(str_arg(v, "name")?)?)),
        "note.save" => state.store()?.save_note(v),
        "tags.aliases.preview" => state.store()?.aliases_preview(v),
        "tags.aliases.update" => state.store()?.aliases_update(v),
        "collections.reorder" => state.store()?.collections_reorder(v),
        "collections.save" => state.store()?.collection_save(v),
        "collections.delete" => state.store()?.collection_delete(v),
        "memory.status" => state.store()?.memory_status(),
        "memory.settings" => state.store()?.memory_settings(v),
        "memory.clear" => state.store()?.memory_clear(v),
        "projects.import.preview" => state.store()?.project_import_preview(v),
        "projects.import.commit" => state.store()?.project_import_commit(v),
        "preferences.list" => state.store()?.preferences_list(v),
        "preferences.get" => state.store()?.preferences_get(v),
        "preferences.put" => state.store()?.preferences_put(v),
        "preferences.clear" => state.store()?.preferences_clear(v),
        "preferences.resetPreview" => state.store()?.preferences_reset_preview(v),
        "preferences.reset" => state.store()?.preferences_reset(v),
        "preferences.target" => {
            let f=state.store()?.file_metadata(str_arg(v,"fileId")?)?;
            Ok(json!({"name":f.name,"target":{"kind":"file","fileId":f.id,"revision":f.revision,"identity":f.identity}}))
        }
        "evidence.document" | "evidence.list" => state.store()?.evidence_read(action,v),
        "research.prepare" => state.store()?.research_prepare(v),
        "research.search" => state.store()?.research_search(v),
        "research.run" => {
            let (pending, generation) = {
                let store = state.store()?;
                (store.prepare_research_run(v)?, state.ai_generation.load(Ordering::SeqCst))
            };
            let Some(pending) = pending else {
                return Ok(json!({"status":"insufficientEvidence","claims":[],"citations":[],"unknowns":[]}));
            };
            let response = pending.send()?;
            let store = state.store()?;
            if state.ai_generation.load(Ordering::SeqCst) != generation {
                return Err(err("RESEARCH_MODEL_CHANGED", "模型设置或资料库已变化，请重新确认"));
            }
            let draft = pending.finish(&store, &response)?;
            let mut preview = draft.preview()?;
            let id = id();
            preview["draftId"] = json!(id);
            *state.research_draft.lock().map_err(|_| err("INTERNAL_ERROR", "研究草稿锁异常"))? =
                Some((id, generation, draft));
            Ok(preview)
        },
        "research.runs.save" => {
            let id = str_arg(v, "draftId")?;
            let store = state.store()?;
            let mut slot = state.research_draft.lock().map_err(|_| err("INTERNAL_ERROR", "研究草稿锁异常"))?;
            if let Some((active_id, generation, draft)) = slot.as_ref().filter(|(active_id, _, _)| active_id == id) {
                if *generation != state.ai_generation.load(Ordering::SeqCst) {
                    *slot = None;
                    return Err(err("RESEARCH_INPUT_CHANGED", "模型设置或资料库已变化，请重新运行"));
                }
                store.save_research_run(active_id, draft)?;
                *slot = None;
            }
            store.research_run_get(id)
        },
        "research.runs.get" => state.store()?.research_run_get(str_arg(v,"id")?),
        "research.runs.list" => state.store()?.research_run_list(v),
        "research.runs.confirm" => state.store()?.research_run_confirm(v),
        "evidence.create" | "evidence.update" => state.store()?.evidence_mutate(action,v),
        "operations.list" => state.store()?.operations_list(v),
        "operations.undo" => state.store()?.operation_undo(v),
        "annotation.get" => state.store()?.annotation_get(str_arg(v,"id")?),
        "annotation.put" => state.store()?.annotation_put(v),
        "annotation.projects" => state.store()?.annotation_projects(str_arg(v,"id")?),
        "projects.list" | "projects.get" => state.store()?.projects_read(action, v),
        action if action.starts_with("branches.") => state.store()?.branch_command(action, v),
        action if action.starts_with("methods.") => state.store()?.method_command(action, v),
        #[cfg(windows)]
        action if action.starts_with("external.read.") => state.external_read_command(action, v),
        #[cfg(not(windows))]
        "external.read.status" => Ok(json!({"supported":false,"active":false,"otherActive":false})),
        "boards.list" | "boards.get" | "boards.exportPreview" => state.store()?.boards_read(action, v),
        "boards.export" => {
            let request = board_export::WriteRequest::parse(v)?;
            let snapshot = state.store()?.board_export_snapshot(&request.board)?;
            snapshot.write_zip(request)
        }
        "boards.create" | "boards.apply" => state.store()?.boards_mutate(action, v),
        "questions.get" | "questions.list" => state.store()?.questions_read(action, v),
        "questions.create" | "questions.update" => state.store()?.questions_mutate(action, v),
        "questions.stage" => state.store()?.questions_stage(v),
        "questions.findings" => state.store()?.question_findings(v),
        "questions.source" => state.store()?.question_finding_source(v),
        "questions.review" => state.store()?.question_review(v),
        "questions.summaries" => state.store()?.question_summaries(v),
        "questions.match" => {
            let batch = state.store()?.question_match_plan(v)?;
            if let Some(batch) = batch {
                let batch = batch.evaluate();
                let result = state.store()?.question_match_commit(batch)?;
                if let Some(summary) = result["summaryId"].as_i64() {
                    let _ = app.emit("question-summaries-changed", summary);
                }
                Ok(result)
            } else {
                Ok(json!({"status":"paused","processedCount":0,"newCount":0,"invalidatedCount":0}))
            }
        }
        "boards.operations.list" | "boards.operations.get" => state.store()?.board_operations_read(action,v),
        "boards.operations.undo" => state.store()?.board_operation_undo(v),
        "projects.create" | "projects.update" | "projects.members.put" | "projects.members.remove" => state.store()?.projects_mutate(action, v),
        "tags.merge.preview" => state.store()?.merge_preview(v),
        "tags.merge" => state.store()?.merge_tags(v),
        "reader.get" => state.store()?.reader_state(v),
        "reader.save" => state.store()?.save_reader_state(v),
        "settings.save" => state.store()?.save_settings(v),
        "files.tags" | "files.favorite" | "files.remove" | "tags.rename" | "tags.delete" => {
            state.store()?.mutate(action, v)
        }
        "repair.cancel" => {
            state.repair.cancel.store(true, Ordering::SeqCst);
            Ok(json_ok())
        }
        "repair.preview" => state.repair.run(|| {
            if state.blocks_exit()
                && (state.transfer.busy.load(Ordering::SeqCst)
                    || state
                        .jobs
                        .lock()
                        .map(|j| j.values().any(|(j, _)| !j.done))
                        .unwrap_or(true))
            {
                return Err(err("TRANSFER_BUSY", "请等待导入或资料交接完成"));
            }
            let old = str_arg(v, "oldRoot")?;
            let new = str_arg(v, "newRoot")?;
            let snapshot = {
                let store = state.store()?;
                path_repair::snapshot(&store, old)?
            };
            let plan = path_repair::preview(snapshot, old, new, &state.repair.cancel)?;
            state.repair.remember(plan)
        }),
        "repair.apply" => state.repair.run(|| {
            if state.transfer.busy.load(Ordering::SeqCst) {
                return Err(err("TRANSFER_BUSY", "请等待资料交接完成"));
            }
            let token = str_arg(v, "token")?;
            let plan = state.repair.get(token)?;
            let checked = path_repair::verify(&plan, v, &state.repair.cancel)?;
            if state.repair.cancel.load(Ordering::SeqCst) {
                return Err(err("REPAIR_CANCELLED", "修复已取消，文件引用未修改"));
            }
            let result = {
                let mut store = state.store()?;
                path_repair::apply(&mut store, &plan, v, checked)?
            };
            state.repair.forget(token);
            Ok(result)
        }),
        "files.relink" => state.store()?.relink(v),
        "undo" => {
            let mut store = state.store()?;
            if let Some(expected) = v.get("expectedId").and_then(Value::as_str) {
                store.undo_checked(expected)
            } else {
                store.undo_last()
            }
        }
        "ocr.pdf.document" => ocr::pdf::document(&*state.store()?,v),
        "ocr.pdf.enqueue" => {if state.transfer.busy.load(Ordering::SeqCst){return Err(err("TRANSFER_BUSY","请等待资料交接完成"));}ocr::pdf::enqueue(&*state.store()?,v)},
        "ocr.document" => ocr::document(&*state.store()?,v),
        "ocr.resolve" => ocr::resolve(&*state.store()?,v),
        "ocr.project" => Ok(json!({"projected":ocr::project_pending(&*state.store()?)?})),
        "ocr.result" => ocr::result(&*state.store()?,str_arg(v,"id")?),
        "ocr.diagnostics" => ocr::diagnostics(&state.store()?.root),
        "ocr.history" => ocr::history(&*state.store()?),
        "ocr.setEnabled" => ocr::set_enabled(&state.store()?.root,v["enabled"].as_bool().ok_or_else(||err("INVALID_INPUT","缺少开关值"))?),
        "ocr.status" => ocr::status(&state.store()?.root),
        "ocr.install" => {
            let _gate=state.ocr.gate.lock().map_err(|_|err("OCR_BUSY","任务锁异常"))?;
            if state.ocr.busy.load(Ordering::SeqCst) {return Err(err("OCR_BUSY","请先暂停并等待离线任务退出"));}
            let root=state.store()?.root.clone();
            let path=Path::new(str_arg(v,"path")?);
            state.ocr.installing.store(true,Ordering::SeqCst);
            let result=ocr::install(&root,path);
            state.ocr.installing.store(false,Ordering::SeqCst);
            result
        },
        "ocr.enqueue" => {if state.transfer.busy.load(Ordering::SeqCst){return Err(err("TRANSFER_BUSY","请等待资料交接完成"));}ocr::enqueue(&*state.store()?,v)},
        "ocr.resume" => {if state.transfer.busy.load(Ordering::SeqCst){return Err(err("TRANSFER_BUSY","请等待资料交接完成"));}ocr::resume(&*state.store()?)},
        "ocr.pause" | "ocr.cancel" | "ocr.clear" => {
            let root=state.store()?.root.clone();
            if action=="ocr.clear" {state.ocr.epoch.fetch_add(1,Ordering::SeqCst);}
            let result=ocr::control(&root,action.trim_start_matches("ocr."),v.get("id").and_then(Value::as_str))?;
            if action=="ocr.clear" {ocr::project_pending(&*state.store()?)?;}
            Ok(result)
        },
        "cache.stats" => {
            let root = state.store()?.root.clone();
            cache::stats(&root)
        }
        "cache.clear" => {
            let root = state.store()?.root.clone();
            state.reader_cache.clear();
            cache::clear(&root)
        }
        "backup.export" => state.store()?.export_backup(Path::new(str_arg(v, "path")?)),
        "backup.restore" => state.transfer.run_named("backup.restore", || state.maintain_visual(std::time::Duration::from_secs(15),|| {
            state.query_service.cancel();state.visual.stop(false)?;
            state.ocr.epoch.fetch_add(1,Ordering::SeqCst);
            ocr::control(&state.store()?.root,"pause",None)?;
            state.semantic.invalidate();
            state.retrieval.clear();
            if state
                .jobs
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "任务锁异常"))?
                .values()
                .any(|(j, _)| !j.done)
            {
                return Err(err("IMPORT_BUSY", "请等待加入任务完成或取消后再恢复"));
            }
            let _gate = state
                .watch
                .gate
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "监听锁异常"))?;
            state.watch.invalidate();
            let mut store = state.store()?;
            #[cfg(windows)]
            state.external_pipe.shutdown();
            state.ai_generation.fetch_add(1, Ordering::SeqCst);
            let result = store.restore_backup(Path::new(str_arg(v, "path")?))?;
            Ok(result)
        })),
        _ => Err(err("UNKNOWN_ACTION", action)),
    }
}
#[tauri::command]
async fn api(
    app: tauri::AppHandle,
    webview: tauri::Webview,
    state: tauri::State<'_, AppState>,
    action: String,
    payload: Option<Value>,
) -> Result<Value> {
    if !matches!(webview.label(), "main" | "floating") { return Err(err("ACCESS_DENIED", "外部网页不能访问资料库")); }
    if (action == "research.run" || action.starts_with("research.runs.")) && webview.label() != "main" {
        return Err(err("ACCESS_DENIED", "项目研究请求仅支持主窗口"));
    }
    if action.starts_with("preferences.") && webview.label()!="main" {return Err(err("ACCESS_DENIED","偏好仅支持主窗口"));}
    if action.starts_with("methods.") && webview.label() != "main" {
        return Err(err("ACCESS_DENIED", "方法模板和运行实例仅支持主窗口"));
    }
    if action.starts_with("external.read.") && webview.label() != "main" {
        return Err(err("ACCESS_DENIED", "外部读取授权仅支持主窗口"));
    }
    if webview.label() != "main" && (action.starts_with("branches.") ||
        (matches!(action.as_str(), "package.plan" | "package.export") && payload.as_ref().and_then(|v| v.get("branchIds")).is_some())) {
        return Err(err("ACCESS_DENIED", "方案分支仅支持主窗口"));
    }
    if webview.label() != "main" && matches!(action.as_str(), "package.plan" | "package.export")
        && payload.as_ref().is_some_and(|v| v.get("boardSelection").is_some()) {
        return Err(err("ACCESS_DENIED", "研究板交接仅支持主窗口"));
    }
    let url=webview.url().map_err(|e|err("ACCESS_DENIED",e))?;
    if !(url.scheme()=="tauri" || (url.scheme()=="http" && matches!(url.host_str(),Some("tauri.localhost")|Some("localhost")))) { return Err(err("ACCESS_DENIED","外部网页不能访问资料库")); }
    let foreground = if action.starts_with("memory.view.") {
        if webview.label()!="main" {return Err(err("ACCESS_DENIED","查看记录仅支持主窗口"));}
        let w=app.get_webview_window("main").ok_or_else(||err("ACCESS_DENIED","主窗口不存在"))?;
        w.is_focused().unwrap_or(false) && w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true)
    } else {false};
    let state = state.inner().clone();
    let payload = payload.unwrap_or(json!({}));
    tauri::async_runtime::spawn_blocking(move || {
        let result = if action.starts_with("memory.view.") {
            if !["memory.view.begin","memory.view.pulse","memory.view.end"].contains(&action.as_str()){return Err(err("UNKNOWN_ACTION",action));}
            let current=app.get_webview_window("main").is_some_and(|w|w.is_focused().unwrap_or(false)&&w.is_visible().unwrap_or(false)&&!w.is_minimized().unwrap_or(true));
            state.store()?.memory_view(&action,&payload,foreground&&current)
        } else {dispatch(&state, &app, &action, &payload)};
        if result.is_ok()
            && matches!(
                action.as_str(),
                "memory.settings"
                    | "memory.clear"
                    | "capture.create"
                    | "capture.reading.save"
                    | "tag.create"
                    | "tag.color"
                    | "tag-groups.update"
                    | "text.save"
                    | "ocr.clear"
                    | "ocr.enqueue"
                    | "ocr.pdf.enqueue"
                    | "ocr.resume"
                    | "index.control"
                    | "semantic.settings.save"
                    | "semantic.clear"
                    | "semantic.cancel"
                    | "tags.rename"
                    | "tags.delete"
                    | "tags.aliases.update"
                    | "collections.reorder"
                    | "tags.merge"
                    | "collections.save"
                    | "collections.delete"
                    | "evidence.create"
                    | "evidence.update"
                    | "operations.undo"
                    | "projects.import.commit"
                    | "annotation.put"
                    | "projects.create"
                    | "boards.create"
                    | "boards.apply"
                    | "preferences.put"
                    | "preferences.clear"
                    | "preferences.reset"
                    | "questions.create"
                    | "questions.update"
                    | "boards.operations.undo"
                    | "projects.update"
                    | "projects.members.put"
                    | "projects.members.remove"
                    | "repair.apply"
                    | "files.tags"
                    | "files.remove"
                    | "files.favorite"
                    | "undo"
                    | "settings.save"
                    | "floating.save"
                    | "floating.topmost"
                    | "floating.resize"
                    | "folders.apply"
                    | "ai.settings.save"
                    | "ai.review.commit"
                    | "ai.enqueue"
                    | "ai.retry_failed"
                    | "ai.cancel"
                    | "ai.confirm"
                    | "backup.restore"
                    | "package.import"
                    | "recovery.dismiss"
                    | "backup.export"
            )
        {
            let _ = app.emit("library-changed", ());
        }
        result
    })
    .await
    .map_err(|e| err("INTERNAL_ERROR", e))?
}
pub fn run() {
    let mut context = tauri::generate_context!();
    // An explicit library directory also isolates WebView state for testing or
    // managed deployments. Normal installations use the OS app-data directory.
    if let Some(root) = std::env::var_os("SHIQIAN_DATA_DIR") {
        // An isolated library must not activate a user's already-running normal
        // instance. Keep the single-instance lock scoped to its data directory.
        use sha2::{Digest, Sha256};
        let absolute = std::path::absolute(root).expect("Invalid SHIQIAN_DATA_DIR");
        let digest = format!(
            "{:x}",
            Sha256::digest(absolute.to_string_lossy().to_lowercase().as_bytes())
        );
        context.config_mut().identifier = format!("local.shiqian.isolated.{}", &digest[..16]);
        for window in &mut context.config_mut().app.windows {
            window.create = false;
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app,_,event| {
            if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                if let Some(state)=app.try_state::<AppState>() { if let Err(e)=floating::toggle(app,&state) { let _=app.emit("desktop-error",e); } }
            }
        }).build())
        .plugin(tauri_plugin_single_instance::init(|app,_,_|{if let Some(w)=app.get_webview_window("main"){let _=w.unminimize();let _=w.show();let _=w.set_focus();}}))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app|{
            let root=std::env::var_os("SHIQIAN_DATA_DIR").map(PathBuf::from).unwrap_or(app.path().app_data_dir()?);
            let state=match AppState::new(&root){Ok(state)=>state,Err(error)=>{
                app.dialog().message(format!("资料库无法打开，已停止写入。\n\n{error}\n\n数据目录：{}\n请保留该目录与备份；如果提示版本过新，请使用创建该库的较新版本。",root.display())).title("拾签 · 资料库不可用").kind(tauri_plugin_dialog::MessageDialogKind::Error).blocking_show();
                app.handle().exit(1);return Ok(());
            }};app.manage(state.clone());
            if std::env::var_os("SHIQIAN_DATA_DIR").is_some(){
                for config in &app.config().app.windows {tauri::WebviewWindowBuilder::from_config(app,config)?.data_directory(root.join("webview")).build()?;}
            }
            desktop::setup(app.handle(), &state)?;
            let ai_app=app.handle().clone();
            ai_worker::start_worker(state.store.clone(),state.ai_generation.clone(),move || {let _=ai_app.emit("library-changed",());});
            capture_bridge::start(state.store.clone(),state.watch.clone(),state.transfer.clone(),app.handle().clone());
            start_watch(state.clone(),app.handle().clone());
            start_question_checks(state.clone(),app.handle().clone());
            start_index(state.clone(),app.handle().clone());
            {let handle=app.handle().clone();ocr::start(state.store.clone(),state.ocr.clone(),move||{let _=handle.emit("ocr-changed",());let _=handle.emit("library-changed",());});}
            {
                let root = state.store()?.root.clone();
                let state = state.clone();
                std::thread::spawn(move || {
                    while !state.watch.stopped.load(Ordering::SeqCst) {
                        // Avoid database locks and yield filesystem work behind foreground tasks.
                        if !state.blocks_exit() { let _ = cache::maintain(&root); }
                        for _ in 0..240 {
                            if state.watch.stopped.load(Ordering::SeqCst) { return; }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                    }
                });
            }
            let _=state.refresh_all(app.handle().clone());Ok(())
        })
        .on_window_event(|window, event| {
            // If the main WebView closes without its JS close handler (for example
            // during startup), auxiliary windows must not leave an orphan process.
            if matches!(event, tauri::WindowEvent::Destroyed) && window.label() == "main" {
                window.app_handle().exit(0);
            }
            if window.label() == "floating" && matches!(event, tauri::WindowEvent::Destroyed) {
                let _ = window.app_handle().emit("floating-visibility", json!({"visible":false}));
            }

        })
        .invoke_handler(tauri::generate_handler![api])
        .build(context).expect("拾签启动失败")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if let Some(state) = app.try_state::<AppState>() {
                    if state.blocks_exit() {
                        api.prevent_exit();
                        let _ = app.emit("exit-blocked", ());
                    } else if !state.query_service.exit_ready() || !state.region_service.exit_ready() {
                        api.prevent_exit();
                        if !state.query_exit_pending.swap(true,Ordering::SeqCst) {
                            let state=(*state).clone();let handle=app.clone();
                            std::thread::spawn(move|| {
                                match state.region_service.shutdown(std::time::Duration::from_secs(5)).and_then(|_|state.query_service.shutdown(std::time::Duration::from_secs(5))) {
                                    Ok(())=>handle.exit(0),
                                    Err(error)=>{
                                        state.query_exit_pending.store(false,Ordering::SeqCst);
                                        handle.dialog().message(format!("退出暂未完成，查询已暂停。请稍后重试退出。\n\n{error}")).title("拾签 · 等待查询资源释放").kind(tauri_plugin_dialog::MessageDialogKind::Error).blocking_show();
                                    }
                                }
                            });
                        }
                    } else {
                        #[cfg(windows)]
                        state.external_pipe.shutdown();
                        state.query_service.cancel();state.visual.shutdown();state.ocr.stop.store(true,Ordering::SeqCst);state.ocr.epoch.fetch_add(1,Ordering::SeqCst);if let Ok(_gate)=state.watch.gate.lock(){state.watch.stopped.store(true,Ordering::SeqCst);state.watch.invalidate();}
                        floating::save_geometry(app, &state);
                    }
                }
            }
        });
}

#[cfg(test)]
mod visual_runner_experiment;

#[cfg(windows)]
#[allow(dead_code)]
mod visual_runner_session;

#[cfg(windows)]
#[allow(dead_code)]
mod visual_runner_control;

#[allow(dead_code)]
mod visual_runner_contract;

#[allow(dead_code)]
mod visual_runner_protocol;
#[cfg(windows)]
#[allow(dead_code)]
mod visual_runner_assets;

mod visual_query_service;

mod visual_runner_install;
#[cfg(windows)]
mod visual_runner_runtime;

//! Opt-in bounded visual query. No default search/ranking changes or vector injection API.
use crate::{
    db::Store, model::*, retrieval, visual_capability, visual_host, visual_index, visual_scope,
};
use crate::{preference_query, preference_rank, preference_signals};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreferenceInput {
    #[serde(default)]
    enabled: bool,
    mode: Option<String>,
    scope: Option<String>,
    project_id: Option<String>,
    scene: Option<String>,
    dimension: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    algorithm: Option<preference_rank::Algorithm>,
}

// Disabled input is normalized to the original request before ordinary retrieval.
fn split_request(value: &Value) -> Result<(Value, Option<PreferenceInput>)> {
    if value.to_string().len() > 65536 {
        return Err(err("INVALID_INPUT", "查询请求超出大小限制"));
    }
    let mut ordinary = value.clone();
    let object = ordinary
        .as_object_mut()
        .ok_or_else(|| err("INVALID_INPUT", "查询请求必须为对象"))?;
    let mut selected = None;
    if let Some(preference) = object.remove("preference") {
        let input: PreferenceInput =
            serde_json::from_value(preference).map_err(|e| err("INVALID_INPUT", e))?;
        if input.enabled {
            let scene = input.scene.as_deref().unwrap_or("");
            let scope = input.scope.as_deref().unwrap_or("");
            let dimension = input.dimension.as_deref().unwrap_or("");
            let mode = input.mode.as_deref().unwrap_or("");
            let project_valid = match scope {
                "library" => input.project_id.is_none(),
                "project" => input
                    .project_id
                    .as_ref()
                    .is_some_and(|id| !id.trim().is_empty() && id.trim() == id && id.len() <= 128),
                _ => false,
            };
            if !project_valid
                || scene.trim() != scene
                || !(1..=64).contains(&scene.chars().count())
                || !["overall", "space", "shelter", "materials", "conditions"].contains(&dimension)
                || !["continue", "diverge", "cross"].contains(&mode)
            {
                return Err(err("INVALID_INPUT", "偏好范围、场景、维度或模式无效"));
            }
            if mode != "continue" {
                return Err(err("PREFERENCE_MODE_NOT_READY", "此探索模式仍待验证"));
            }
            selected = Some(input);
        }
    }
    Ok((ordinary, selected))
}
#[cfg(test)]
fn ordinary_request(value: &Value) -> Result<Value> {
    Ok(split_request(value)?.0)
}

fn preference_key(input: &Option<PreferenceInput>) -> String {
    input
        .as_ref()
        .map(|p| serde_json::to_string(p).unwrap())
        .unwrap_or_default()
}
#[derive(Default)]
pub struct Control {
    busy: AtomicBool,
    #[cfg(all(test, windows))]
    maintenance_paused: AtomicBool,
    #[cfg(all(test, windows))]
    strict_encoding: AtomicBool,
    epoch: AtomicU64,
    sessions: Mutex<HashMap<String, Session>>,
    text_vectors: Mutex<HashMap<String, (i64, Value)>>,
}
// Derived text only: exact request bytes + library + compiled model space, never persisted.
fn text_key(root: &std::path::Path, text: &str) -> String {
    use sha2::{Digest, Sha256};
    let bytes = serde_json::to_vec(&(root, visual_host::SPACE, text)).unwrap();
    format!("{:x}", Sha256::digest(bytes))
}
impl Control {
    fn cached_text(&self, key: &str, at: i64) -> Result<Option<Value>> {
        let mut cache = self
            .text_vectors
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "文本缓存锁异常"))?;
        cache.retain(|_, (created, _)| at >= *created && at - *created < 600000);
        Ok(cache.get(key).map(|(_, v)| v.clone()))
    }
    fn remember_text(&self, key: String, value: Value, at: i64) -> Result<()> {
        visual_index::vector(&value)?;
        // Store only the bounded vector DTO, never arbitrary encoder metadata.
        let value = json!({"spaceId":visual_host::SPACE,"vector":value["vector"],"truncated":value["truncated"].as_bool().unwrap_or(false)});
        let mut cache = self
            .text_vectors
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "文本缓存锁异常"))?;
        cache.retain(|_, (created, _)| at >= *created && at - *created < 600000);
        if cache.len() >= 16 && !cache.contains_key(&key) {
            if let Some(old) = cache
                .iter()
                .min_by(|a, b| a.1 .0.cmp(&b.1 .0).then(a.0.cmp(b.0)))
                .map(|(k, _)| k.clone())
            {
                cache.remove(&old);
            }
        }
        cache.insert(key, (at, value));
        Ok(())
    }
}
struct Session {
    created: i64,
    fingerprint: String,
    data: String,
    cache: String,
    root: std::path::PathBuf,
    files: Vec<Value>,
    visual_candidates: usize,
    reason: Option<String>,
    preference_key: String,
    preference: Option<Arc<Mutex<preference_query::DetachedOutcome>>>,
    preference_summary: Option<Value>,
}
fn page_value(s: &Session, id: &str, offset: usize, limit: usize) -> Value {
    let files: Vec<_> = s.files.iter().skip(offset).take(limit).cloned().collect();
    let mut result = json!({"sessionId":id,"files":files,"total":s.files.len(),"returned":files.len(),"visualCandidates":s.visual_candidates,"fallbackReason":s.reason,"ranking":"rrf","queryFingerprint":s.fingerprint,"snapshotOnly":true,"stablePagination":true,"truncated":false,"hasMore":offset.saturating_add(files.len())<s.files.len()});
    if let Some(summary) = &s.preference_summary {
        result["preference"] = summary.clone();
    }
    result
}
pub fn page(store: &Store, control: &Control, v: &Value) -> Result<Value> {
    #[cfg(all(test, windows))]
    control.admit()?;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Page {
        session_id: String,
        request: Value,
        offset: usize,
        limit: usize,
    }
    if v.to_string().len() > 65536 {
        return Err(err("INVALID_INPUT", "分页请求过大"));
    }
    let p: Page = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    if p.session_id.len() > 128 || p.limit == 0 || p.limit > 100 || p.offset > 10000 {
        return Err(err("INVALID_INPUT", "分页范围无效"));
    }
    let (ordinary, preference) = split_request(&p.request)?;
    let q = retrieval::Request::parse(&ordinary)?.prepare(store)?;
    let epoch = control.epoch.load(Ordering::SeqCst);
    let mut sessions = control
        .sessions
        .lock()
        .map_err(|_| err("VISUAL_BUSY", "会话锁异常"))?;
    let s = sessions
        .get(&p.session_id)
        .ok_or_else(|| err("VISUAL_STALE", "会话已过期，请重新查询"))?;
    let valid = (|| -> Result<bool> {
        if now() - s.created >= 600000
            || s.root != store.root
            || s.fingerprint != retrieval::fingerprint(&q)
            || s.preference_key != preference_key(&preference)
            || s.data != retrieval::data_stamp(store)?
            || s.cache != visual_index::cache_stamp(&store.root)?
        {
            return Ok(false);
        }
        for file in &s.files {
            if epoch != control.epoch.load(Ordering::SeqCst) {
                return Ok(false);
            }
            let id = file["id"]
                .as_str()
                .ok_or_else(|| err("VISUAL_STALE", "资料身份无效"))?;
            if let Some(digest) = file["visualMatch"]["sourceDigest"].as_str() {
                if visual_index::source_digest(store, id)? != digest {
                    return Ok(false);
                }
            } else if file["status"] == "available" {
                let path = file["path"].as_str().unwrap_or("");
                let m = crate::fsops::inspect(std::path::Path::new(path))?;
                if file["revision"] != m.revision || file["identity"] != m.identity {
                    return Ok(false);
                }
            }
        }
        Ok(true)
    })()
    .unwrap_or(false);
    if !valid || epoch != control.epoch.load(Ordering::SeqCst) {
        sessions.remove(&p.session_id);
        return Err(err("VISUAL_STALE", "查询条件、原件或索引已变化"));
    }
    Ok(page_value(s, &p.session_id, p.offset, p.limit))
}
impl Control {
    pub(crate) fn reset_after_maintenance(&self) -> Result<()> {
        self.cancel();
        self.text_vectors
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "文本缓存锁异常"))?
            .clear();
        Ok(())
    }
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.clear();
        }
    }
}
pub(crate) fn validate_preference_page(
    shared: Arc<Mutex<Store>>,
    control: &Control,
    request: &Value,
    value: Value,
) -> Result<Value> {
    let id = value["sessionId"]
        .as_str()
        .ok_or_else(|| err("VISUAL_STALE", "会话身份无效"))?;
    let epoch = control.epoch.load(Ordering::SeqCst);
    let (proof, data, cache, root) = {
        let sessions = control
            .sessions
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "会话锁异常"))?;
        let session = sessions
            .get(id)
            .ok_or_else(|| err("VISUAL_STALE", "会话已失效"))?;
        (
            session.preference.clone(),
            session.data.clone(),
            session.cache.clone(),
            session.root.clone(),
        )
    };
    if let Some(proof) = proof {
        let proof = proof
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "偏好会话锁异常"))?;
        let current = || control.epoch.load(Ordering::SeqCst) == epoch;
        let baseline = || {
            shared.lock().ok().is_some_and(|s| {
                s.root == root
                    && retrieval::data_stamp(&s).is_ok_and(|v| v == data)
                    && visual_index::cache_stamp(&root).is_ok_and(|v| v == cache)
            })
        };
        let offset = request["offset"].as_u64().unwrap_or(0) as usize;
        let limit = request["limit"].as_u64().unwrap_or(0) as usize;
        if let Err(error) = proof.page(
            &shared,
            &proof.outcome.identity,
            offset,
            limit,
            &current,
            &baseline,
        ) {
            control
                .sessions
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "会话锁异常"))?
                .remove(id);
            return Err(error);
        }
    }
    if epoch != control.epoch.load(Ordering::SeqCst) {
        return Err(err("VISUAL_STALE", "查询已取消"));
    }
    Ok(value)
}
// Experimental coordinator hooks; absent from release builds.
#[cfg(all(test, windows))]
impl Control {
    pub(crate) fn require_encoding_errors(&self) {
        self.strict_encoding.store(true, Ordering::SeqCst);
    }
    pub(crate) fn begin_maintenance(&self) {
        self.maintenance_paused.store(true, Ordering::SeqCst);
        self.cancel();
    }
    fn admit(&self) -> Result<()> {
        if self.maintenance_paused.load(Ordering::SeqCst) {
            return Err(err("VISUAL_PAUSED", "查询维护中"));
        }
        Ok(())
    }
    pub(crate) fn drain_and_clear(&self, timeout: std::time::Duration) -> Result<()> {
        if !self.maintenance_paused.load(Ordering::SeqCst) {
            return Err(err("VISUAL_BUSY", "必须先暂停查询"));
        }
        let start = std::time::Instant::now();
        while self.busy.load(Ordering::SeqCst) {
            if start.elapsed() >= timeout {
                return Err(err("VISUAL_TIMEOUT", "等待旧查询结束超时，保持暂停"));
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // Admission is closed and publication has finished: no late cache write.
        self.text_vectors
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "文本缓存锁异常"))?
            .clear();
        Ok(())
    }
    pub(crate) fn end_maintenance(&self) {
        self.maintenance_paused.store(false, Ordering::SeqCst);
    }
}
struct Busy<'a>(&'a AtomicBool);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
pub fn run(shared: Arc<Mutex<Store>>, control: &Control, v: &Value) -> Result<Value> {
    run_with(shared, control, v, |cap, text, current| {
        visual_host::encode_text(cap, text, 0, current)
    })
}
pub(crate) fn run_with(
    shared: Arc<Mutex<Store>>,
    control: &Control,
    v: &Value,
    encode: impl FnOnce(&std::path::Path, &str, &dyn Fn() -> bool) -> Result<Value>,
) -> Result<Value> {
    run_with_policy(shared, control, v, false, encode)
}
pub(crate) fn run_with_policy(
    shared: Arc<Mutex<Store>>,
    control: &Control,
    v: &Value,
    strict: bool,
    encode: impl FnOnce(&std::path::Path, &str, &dyn Fn() -> bool) -> Result<Value>,
) -> Result<Value> {
    let (ordinary, preference_input) = split_request(v)?;
    let v = &ordinary;
    #[cfg(all(test, windows))]
    control.admit()?;
    if control
        .busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(err("VISUAL_BUSY", "已有视觉查询运行"));
    }
    let _busy = Busy(&control.busy);
    let epoch = control.epoch.load(Ordering::SeqCst);
    #[cfg(all(test, windows))]
    control.admit()?;
    let current = || control.epoch.load(Ordering::SeqCst) == epoch;
    let (q, root, stamp, cache_stamp, preflight) = {
        let s = shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
        let q = retrieval::Request::parse(v)?.prepare(&s)?;
        if preference_input.is_some() && q.sort != "relevance" {
            return Err(err("INVALID_INPUT", "偏好排序需要相关度排序"));
        }
        if q.offset != 0 {
            return Err(err("VISUAL_LIMIT", "视觉查询暂不支持分页，请重新查询"));
        }
        let stamp = retrieval::data_stamp(&s)?;
        let cache_stamp = visual_index::cache_stamp(&s.root)?;
        let preflight = if !q.text.trim().is_empty()
            && visual_capability::status(&s.root)["installed"] == true
        {
            let scope = visual_scope::prepare(&s, v)?;
            let ids: Vec<String> = scope["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["fileId"].as_str().unwrap().to_owned())
                .collect();
            if ids.len() > 50 {
                return Err(err("VISUAL_LIMIT", "视觉排名每次最多核验 50 张图片"));
            }
            if ids.is_empty() {
                Some("no-image-candidates")
            } else if !visual_index::has_candidates(&s.root, &ids)? {
                Some("no-indexed-images")
            } else {
                None
            }
        } else {
            None
        };
        (q, s.root.clone(), stamp, cache_stamp, preflight)
    };
    let key = text_key(&root, &q.text);
    let mut reused = false;
    let mut reason = None;
    let encoded = if q.text.trim().is_empty() {
        reason = Some("empty-query".to_string());
        None
    } else if !visual_capability::status(&root)["installed"]
        .as_bool()
        .unwrap_or(false)
    {
        reason = Some("not-installed".to_string());
        None
    } else if let Some(skipped) = preflight {
        reason = Some(skipped.to_owned());
        None
    } else if let Some(value) = control.cached_text(&key, now())? {
        reused = true;
        Some(value)
    } else {
        match encode(&visual_capability::location(&root), &q.text, &current) {
            Ok(v) => Some(v),
            Err(e) => {
                if strict {
                    return Err(e);
                }
                #[cfg(all(test, windows))]
                if control.strict_encoding.load(Ordering::SeqCst) {
                    return Err(e);
                }
                reason = Some(e);
                None
            }
        }
    };
    if !current() {
        return Err(err("VISUAL_CANCELLED", "视觉查询已取消"));
    }
    let s = shared
        .lock()
        .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
    if stamp != retrieval::data_stamp(&s)? || cache_stamp != visual_index::cache_stamp(&s.root)? {
        return Err(err("VISUAL_STALE", "查询期间资料或索引已变化，请重试"));
    }
    let local = if q.search_mode == "semantic" {
        vec![]
    } else {
        retrieval::local_candidates(&s, &q)?
    };
    let cache_value = encoded.clone();
    let hits = if let Some(vector) = encoded {
        let scope = visual_scope::prepare(&s, v)?;
        let ids: Vec<String> = scope["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["fileId"].as_str().unwrap().to_owned())
            .collect();
        retrieval::scoped_hits(&s, &q, visual_index::rank(&s, &ids, &vector)?)?
    } else {
        vec![]
    };
    let ids = retrieval::order(&local, &hits, "rrf");

    let limit = if q.limit <= 0 { 100 } else { q.limit.min(100) } as usize;
    let mut files = vec![];
    for id in ids {
        let mut file =
            local.iter().find(|f| f["id"] == id).cloned().unwrap_or(
                serde_json::to_value(s.file(&id)?).map_err(|e| err("VISUAL_PROTOCOL", e))?,
            );
        if let Some(hit) = hits.iter().find(|h| h.id == id) {
            file["visualMatch"] = json!({"source":"visual","score":hit.score,"spaceId":visual_host::SPACE,"confidence":false,"sourceDigest":hit.stamp});
        }
        files.push(file);
    }
    if !current() {
        return Err(err("VISUAL_CANCELLED", "视觉查询已取消"));
    }
    if stamp != retrieval::data_stamp(&s)? || cache_stamp != visual_index::cache_stamp(&s.root)? {
        return Err(err("VISUAL_STALE", "生成结果期间资料已变化"));
    }
    let mut preference = None;
    let mut preference_summary = None;
    let key_preference = preference_key(&preference_input);
    let context = if let Some(input) = &preference_input {
        if q.sort != "relevance" {
            return Err(err("INVALID_INPUT", "偏好排序需要相关度排序"));
        }
        let scope = if input.scope.as_deref() == Some("project") {
            preference_rank::Scope::Project(input.project_id.clone().unwrap())
        } else {
            preference_rank::Scope::Library
        };
        let dimension = match input.dimension.as_deref().unwrap() {
            "space" => preference_rank::Dimension::Space,
            "shelter" => preference_rank::Dimension::Shelter,
            "materials" => preference_rank::Dimension::Materials,
            "conditions" => preference_rank::Dimension::Conditions,
            _ => preference_rank::Dimension::Overall,
        };
        match preference_signals::collect(&s, scope, input.scene.as_deref().unwrap(), dimension) {
            Ok(plan) => Some(plan.context),
            Err(error) if error.starts_with("PREFERENCE_STALE") => {
                preference_summary =
                    Some(json!({"applied":false,"fallbackReason":"scope-unavailable"}));
                None
            }
            Err(error) => return Err(error),
        }
    } else {
        None
    };
    drop(s);
    if let Some(context) = context {
        if hits.is_empty() || files.len() > 50 {
            preference_summary = Some(
                json!({"applied":false,"fallbackReason":if hits.is_empty(){"no-visual-results"}else{"candidate-limit"}}),
            );
        } else {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            let library_id: String = {
                let s = shared
                    .lock()
                    .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
                s.conn
                    .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                        r.get(0)
                    })
                    .map_err(sql_err)?
            };
            let reader = preference_signals::open_reader(&root, &library_id)?;
            let mut candidates = Vec::new();
            for file in &files {
                if !current() {
                    return Err(err("VISUAL_CANCELLED", "查询已取消"));
                }
                let exact = file["searchMatch"]["sources"]
                    .as_array()
                    .is_some_and(|sources| {
                        sources
                            .iter()
                            .any(|s| s["kind"] == "filename" && s["exact"] == true)
                    });
                let vector = if !exact
                    && file["visualMatch"].is_object()
                    && std::time::Instant::now() < deadline
                {
                    visual_index::preference_vector(&reader, file["id"].as_str().unwrap())?
                        .1
                        .map(|v| preference_rank::Vector {
                            space: v["spaceId"].as_str().unwrap().into(),
                            values: v["vector"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .map(|v| v.as_f64().unwrap())
                                .collect(),
                        })
                } else {
                    None
                };
                candidates.push(preference_rank::Candidate {
                    id: file["id"].as_str().unwrap().into(),
                    pinned: exact,
                    vector,
                });
            }
            let baseline = || {
                shared.lock().ok().is_some_and(|s| {
                    s.root == root
                        && retrieval::data_stamp(&s).is_ok_and(|v| v == stamp)
                        && visual_index::cache_stamp(&root).is_ok_and(|v| v == cache_stamp)
                })
            };
            let space = preference_rank::Space {
                id: visual_host::SPACE.into(),
                dimensions: 512,
            };
            let fingerprint = retrieval::fingerprint(&q);
            let budget = preference_query::Budget::new(deadline, &current);
            let result = preference_query::run_detached(
                shared.clone(),
                preference_query::Request {
                    query_fingerprint: &fingerprint,
                    algorithm: preference_input
                        .as_ref()
                        .unwrap()
                        .algorithm
                        .unwrap_or_default(),
                    context: &context,
                    space: &space,
                    candidates: &candidates,
                },
                &budget,
                &baseline,
            )?;
            // The preference pass may take time. Recheck all visual candidates,
            // including files that did not provide preference feedback.
            for file in &files {
                if !current() {
                    return Err(err("VISUAL_CANCELLED", "查询已取消"));
                }
                if let Some(expected) = file["visualMatch"]["sourceDigest"].as_str() {
                    if visual_index::source_digest(&reader, file["id"].as_str().unwrap())?
                        != expected
                    {
                        return Err(err("VISUAL_STALE", "候选原件在偏好计算期间变化"));
                    }
                }
            }
            let old = files;
            files = result
                .outcome
                .ids
                .iter()
                .map(|id| old.iter().find(|f| f["id"] == *id).unwrap().clone())
                .collect();
            preference_summary = Some(json!({"applied":result.outcome.fallback.is_none(),
                "fallback":result.outcome.fallback,"explanation":result.outcome.explanation}));
            preference = Some(Arc::new(Mutex::new(result)));
        }
    }
    let s = shared
        .lock()
        .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
    if s.root != root
        || stamp != retrieval::data_stamp(&s)?
        || cache_stamp != visual_index::cache_stamp(&root)?
        || !current()
    {
        return Err(err("VISUAL_STALE", "发布前查询已变化"));
    }
    let session = Session {
        created: now(),
        fingerprint: retrieval::fingerprint(&q),
        data: stamp,
        cache: cache_stamp,
        root: s.root.clone(),
        files,
        visual_candidates: hits.len(),
        reason,
        preference_key: key_preference,
        preference,
        preference_summary,
    };
    let id = crate::model::id();
    let mut result = page_value(&session, &id, 0, limit);
    result["textEncodingReused"] = json!(reused);
    let mut sessions = control
        .sessions
        .lock()
        .map_err(|_| err("VISUAL_BUSY", "会话锁异常"))?;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "查询已取消"));
    }
    sessions.retain(|_, s| now() - s.created < 600000);
    if sessions.len() >= 16 {
        if let Some(old) = sessions
            .iter()
            .min_by_key(|(_, s)| s.created)
            .map(|(id, _)| id.clone())
        {
            sessions.remove(&old);
        }
    }
    let used: usize = sessions
        .values()
        .map(|s| serde_json::to_vec(&s.files).unwrap().len())
        .sum();
    if used + serde_json::to_vec(&session.files).unwrap().len() > 32 * 1024 * 1024 {
        return Err(err("VISUAL_LIMIT", "视觉会话容量已满，请缩小范围"));
    }
    // Publish only after all source/data/epoch checks succeeded. Cancellation
    // invalidates query sessions; these independent pure text vectors may survive it.
    if let Some(value) = cache_value {
        if !reused {
            control.remember_text(key, value, now())?;
        }
    }
    sessions.insert(id, session);
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn indexed_preference_fixture() -> (crate::fsops::TmpDir, Arc<Mutex<Store>>, Value) {
        let (d, shared) = fixture();
        let mut values = vec![0.; 512];
        values[0] = 1.;
        let vector = json!({"spaceId":visual_host::SPACE,"vector":values});
        {
            let mut store = shared.lock().unwrap();
            for i in 0..2 {
                let path = d.path().join(format!("reference-{i}.png"));
                image::RgbImage::from_pixel(8, 8, image::Rgb([i, 90, 70]))
                    .save(&path)
                    .unwrap();
                store
                    .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
                    .unwrap();
            }
            let mut stmt = store.conn.prepare("SELECT id FROM files").unwrap();
            let ids: Vec<String> = stmt
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            drop(stmt);
            for id in ids {
                let prepared = visual_index::prepare(&store, &id).unwrap();
                visual_index::commit(&store, &prepared, &vector, 1, || true).unwrap();
                let file = store.file_metadata(&id).unwrap();
                store.preferences_put(&json!({"scope":"library","scene":"展馆","dimension":"overall",
                    "target":{"kind":"file","fileId":id,"revision":file.revision,"identity":file.identity},
                    "decision":"liked","note":"","expectedVersion":0,"expectedScopeVersion":1})).unwrap();
            }
            let cap = visual_capability::location(&store.root);
            std::fs::create_dir_all(&cap).unwrap();
            std::fs::write(cap.join("encoder.manifest.json"), b"mock-presence-only").unwrap();
        }
        (d, shared, vector)
    }
    #[test]
    fn preference_query_registers_proof_and_service_pages_expire() {
        let (_d, shared, vector) = indexed_preference_fixture();
        let control = Arc::new(Control::default());
        let service = crate::visual_query_service::Service::new(control.clone());
        let mut request = request();
        request["query"]["text"] = json!("unmatched visual description");
        request["query"]["sort"] = json!("relevance");
        request["preference"] = json!({"enabled":true,"mode":"continue","scope":"library","scene":"展馆","dimension":"overall"});
        let first = run_with(shared.clone(), &control, &request, |_, _, _| {
            Ok(vector.clone())
        })
        .unwrap();
        assert_eq!(first["total"], 3);
        assert_eq!(first["preference"]["explanation"]["kind"], "resolved");
        let page_request = next(&first["sessionId"], request.clone(), 0);
        let page = service.page_shared(shared.clone(), &page_request).unwrap();
        assert_eq!(page["files"], json!([first["files"][0]]));
        {
            let store = shared.lock().unwrap();
            let other = Store::open(&store.root).unwrap();
            other
                .conn
                .execute(
                    "UPDATE preference_feedback SET version=version+1 WHERE decision IS NOT NULL",
                    [],
                )
                .unwrap();
        }
        assert!(service.page_shared(shared.clone(), &page_request).is_err());
        request["preference"]["enabled"] = json!(false);
        let ordinary = run_with(shared.clone(), &control, &request, |_, _, _| {
            panic!("text cache reuse")
        })
        .unwrap();
        assert_eq!(ordinary["files"], first["files"]);
        assert!(ordinary.get("preference").is_none());
        service.cancel();
        assert!(service
            .page_shared(shared, &next(&ordinary["sessionId"], request, 0))
            .is_err());
    }
    #[test]
    fn project_preferences_keep_opposite_decisions_and_context_pages_isolated() {
        let (_d, shared, vector) = indexed_preference_fixture();
        let mut projects = Vec::new();
        {
            let mut store = shared.lock().unwrap();
            let feedback = store.preferences_list(&json!({"scope":"library"})).unwrap();
            for decision in ["liked", "unsuitable"] {
                let project = store
                    .projects_mutate("projects.create", &json!({"name":decision}))
                    .unwrap()["project"]
                    .clone();
                let pid = project["id"].as_str().unwrap();
                for item in feedback["items"].as_array().unwrap() {
                    let version: i64 = store
                        .conn
                        .query_row("SELECT version FROM projects WHERE id=?", [pid], |row| {
                            row.get(0)
                        })
                        .unwrap();
                    store.projects_mutate("projects.members.put", &json!({"projectId":pid,"fileId":item["target"]["fileId"],"expectedVersion":version,"expectedMemberVersion":0,"intent":"isolation test","state":"reference"})).unwrap();
                    store.preferences_put(&json!({"scope":"project","projectId":pid,"scene":"展馆","dimension":"overall","target":item["target"],"decision":decision,"note":"","expectedVersion":0,"expectedScopeVersion":1})).unwrap();
                }
                projects.push(project["id"].clone());
            }
        }
        let control = Arc::new(Control::default());
        let service = crate::visual_query_service::Service::new(control.clone());
        let mut request = request();
        request["query"]["text"] = json!("unmatched visual description");
        request["query"]["sort"] = json!("relevance");
        request["preference"] = json!({"enabled":true,"mode":"continue","scope":"project","projectId":projects[0],"scene":"展馆","dimension":"overall"});
        let first = run_with(shared.clone(), &control, &request, |_, _, _| {
            Ok(vector.clone())
        })
        .unwrap();
        assert_eq!(first["preference"]["explanation"]["kind"], "resolved");
        assert_eq!(first["preference"]["explanation"]["positive_sources"], 3);
        assert_eq!(first["preference"]["explanation"]["negative_sources"], 0);
        assert!(service
            .page_shared(
                shared.clone(),
                &next(&first["sessionId"], request.clone(), 1)
            )
            .is_ok());
        for change in ["project", "scene", "dimension"] {
            let current = run_with(shared.clone(), &control, &request, |_, _, _| {
                panic!("reuse encoding")
            })
            .unwrap();
            assert!(service
                .page_shared(
                    shared.clone(),
                    &next(&current["sessionId"], request.clone(), 1)
                )
                .is_ok());
            let mut changed = request.clone();
            match change {
                "project" => changed["preference"]["projectId"] = projects[1].clone(),
                "scene" => changed["preference"]["scene"] = json!("住宅"),
                _ => changed["preference"]["dimension"] = json!("materials"),
            }
            let result = run_with(shared.clone(), &control, &changed, |_, _, _| {
                panic!("context changes must reuse query encoding")
            })
            .unwrap();
            assert_eq!(result["total"], 3);
            assert_eq!(result["preference"]["applied"], false);
            assert_eq!(
                result["preference"]["explanation"]["positive_sources"], 0,
                "{change}"
            );
            assert!(service
                .page_shared(
                    shared.clone(),
                    &next(&current["sessionId"], changed.clone(), 1)
                )
                .is_err());
            assert!(service
                .page_shared(
                    shared.clone(),
                    &next(&result["sessionId"], request.clone(), 1)
                )
                .is_err());
        }
        request["preference"] = json!({"enabled":true,"mode":"continue","scope":"library","scene":"展馆","dimension":"overall"});
        let library = run_with(shared.clone(), &control, &request, |_, _, _| {
            panic!("library scope must reuse query encoding")
        })
        .unwrap();
        assert_eq!(library["preference"]["explanation"]["positive_sources"], 3);
        assert_eq!(library["preference"]["explanation"]["negative_sources"], 0);
        assert!(service
            .page_shared(shared, &next(&library["sessionId"], request, 1))
            .is_ok());
    }
    #[test]
    fn changed_decision_rebuilds_positive_negative_explanation_and_expires_pages() {
        let (directory, shared, vector) = indexed_preference_fixture();
        {
            let mut store = shared.lock().unwrap();
            let path = directory.path().join("fourth.png");
            image::RgbImage::from_pixel(8, 8, image::Rgb([70, 80, 90]))
                .save(&path)
                .unwrap();
            store
                .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
                .unwrap();
            let id: String = store
                .conn
                .query_row("SELECT id FROM files WHERE name='fourth.png'", [], |row| {
                    row.get(0)
                })
                .unwrap();
            let prepared = visual_index::prepare(&store, &id).unwrap();
            visual_index::commit(&store, &prepared, &vector, 1, || true).unwrap();
            let file = store.file_metadata(&id).unwrap();
            store.preferences_put(&json!({"scope":"library","scene":"展馆","dimension":"overall","target":{"kind":"file","fileId":id,"revision":file.revision,"identity":file.identity},"decision":"liked","note":"","expectedVersion":0,"expectedScopeVersion":1})).unwrap();
        }
        let control = Arc::new(Control::default());
        let service = crate::visual_query_service::Service::new(control.clone());
        let mut request = request();
        request["query"]["text"] = json!("unmatched visual description");
        request["query"]["sort"] = json!("relevance");
        request["preference"] = json!({"enabled":true,"mode":"continue","scope":"library","scene":"展馆","dimension":"overall"});
        let first = run_with(shared.clone(), &control, &request, |_, _, _| {
            Ok(vector.clone())
        })
        .unwrap();
        assert_eq!(first["preference"]["explanation"]["positive_sources"], 4);
        assert!(service
            .page_shared(
                shared.clone(),
                &next(&first["sessionId"], request.clone(), 1)
            )
            .is_ok());
        let root = shared.lock().unwrap().root.clone();
        let mut writer = Store::open(&root).unwrap();
        let list = writer
            .preferences_list(&json!({"scope":"library"}))
            .unwrap();
        let item = &list["items"][0];
        let mut update = json!({"scope":"library","scene":item["scene"],"dimension":item["dimension"],"target":item["target"],"decision":"unsuitable","note":"changed direction","expectedVersion":item["version"],"expectedScopeVersion":list["scopeVersion"]});
        assert_eq!(writer.preferences_put(&update).unwrap()["version"], 2);
        assert!(service
            .page_shared(
                shared.clone(),
                &next(&first["sessionId"], request.clone(), 1)
            )
            .is_err());
        let changed = run_with(shared.clone(), &control, &request, |_, _, _| {
            panic!("reuse query encoding")
        })
        .unwrap();
        let explanation = &changed["preference"]["explanation"];
        assert_eq!(explanation["kind"], "resolved");
        assert_eq!(explanation["positive_sources"], 3);
        assert_eq!(explanation["negative_sources"], 1);
        let target = explanation["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["sourceId"] == item["target"]["fileId"])
            .unwrap();
        assert_eq!(target["decision"], "unsuitable");
        assert_eq!(target["version"], 2);
        assert!(writer
            .preferences_put(&update)
            .unwrap_err()
            .starts_with("VERSION_CONFLICT"));
        assert!(service
            .page_shared(
                shared.clone(),
                &next(&changed["sessionId"], request.clone(), 1)
            )
            .is_ok());
        update["expectedVersion"] = json!(2);
        update["decision"] = json!("liked");
        assert_eq!(writer.preferences_put(&update).unwrap()["version"], 3);
        assert!(service
            .page_shared(
                shared.clone(),
                &next(&changed["sessionId"], request.clone(), 1)
            )
            .is_err());
        let restored = run_with(shared.clone(), &control, &request, |_, _, _| {
            panic!("reuse query encoding")
        })
        .unwrap();
        assert_eq!(restored["total"], 4);
        assert_eq!(restored["preference"]["explanation"]["positive_sources"], 4);
        assert_eq!(restored["preference"]["explanation"]["negative_sources"], 0);
        assert!(service
            .page_shared(shared, &next(&restored["sessionId"], request, 1))
            .is_ok());
    }
    #[test]
    fn preference_clear_and_reset_expire_pages_and_requery_uses_current_feedback() {
        for reset in [false, true] {
            let (_d, shared, vector) = indexed_preference_fixture();
            let control = Arc::new(Control::default());
            let service = crate::visual_query_service::Service::new(control.clone());
            let mut request = request();
            request["query"]["text"] = json!("unmatched visual description");
            request["query"]["sort"] = json!("relevance");
            request["preference"] = json!({"enabled":true,"mode":"continue","scope":"library","scene":"展馆","dimension":"overall"});
            let first = run_with(shared.clone(), &control, &request, |_, _, _| {
                Ok(vector.clone())
            })
            .unwrap();
            assert_eq!(first["preference"]["explanation"]["positive_sources"], 3);
            assert_eq!(first["preference"]["explanation"]["kind"], "resolved");
            let old_page = next(&first["sessionId"], request.clone(), 1);
            assert_eq!(
                service.page_shared(shared.clone(), &old_page).unwrap()["returned"],
                1
            );

            // Exercise actual user operations through a separate connection, not
            // direct SQL changes or in-process notification/cancellation.
            let root = shared.lock().unwrap().root.clone();
            let mut writer = Store::open(&root).unwrap();
            let before = writer
                .preferences_list(&json!({"scope":"library"}))
                .unwrap();
            let item = &before["items"][0];
            if reset {
                let preview = writer
                    .preferences_reset_preview(&json!({"scope":"library"}))
                    .unwrap();
                assert_eq!(preview["count"], 3);
                // Preview must leave a live result/page usable.
                assert!(service.page_shared(shared.clone(), &old_page).is_ok());
                assert_eq!(
                    writer
                        .preferences_reset(&json!({"scope":"library",
                    "expectedScopeVersion":preview["scopeVersion"],"expectedPreviewToken":preview["previewToken"]}))
                        .unwrap()["count"],
                    3
                );
            } else {
                writer.preferences_clear(&json!({"scope":"library","scene":item["scene"],
                    "dimension":item["dimension"],"target":item["target"],
                    "expectedVersion":item["version"],"expectedScopeVersion":before["scopeVersion"]})).unwrap();
            }
            let error = service.page_shared(shared.clone(), &old_page).unwrap_err();
            assert!(
                error.starts_with("VISUAL_STALE") || error.starts_with("PREFERENCE_STALE"),
                "{error}"
            );
            // Once rejected, the old session must not publish even its first page.
            assert!(service
                .page_shared(
                    shared.clone(),
                    &next(&first["sessionId"], request.clone(), 0)
                )
                .is_err());
            let fresh = run_with(shared.clone(), &control, &request, |_, _, _| {
                panic!("feedback operations must not re-encode the query")
            })
            .unwrap();
            assert_eq!(fresh["total"], 3);
            assert_eq!(fresh["preference"]["applied"], false);
            assert_eq!(
                fresh["preference"]["explanation"]["kind"],
                "source_upper_bound"
            );
            assert_eq!(
                fresh["preference"]["explanation"]["positive_sources"],
                if reset { 0 } else { 2 }
            );
            assert!(service
                .page_shared(
                    shared.clone(),
                    &next(&fresh["sessionId"], request.clone(), 1)
                )
                .is_ok());
            let after = writer
                .preferences_list(&json!({"scope":"library"}))
                .unwrap();
            assert_eq!(after["items"].as_array().unwrap().len(), 3);
            assert_eq!(
                after["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["state"] == "cleared")
                    .count(),
                if reset { 3 } else { 1 }
            );

            request["preference"]["enabled"] = json!(false);
            let ordinary = run_with(shared.clone(), &control, &request, |_, _, _| {
                panic!("closing preferences must reuse the ordinary query vector")
            })
            .unwrap();
            assert!(ordinary.get("preference").is_none());
            assert_eq!(ordinary["files"], fresh["files"]);
            let mut ids = Vec::new();
            for offset in 0..3 {
                let page = service
                    .page_shared(
                        shared.clone(),
                        &next(&ordinary["sessionId"], request.clone(), offset),
                    )
                    .unwrap();
                let fallback_page = service
                    .page_shared(
                        shared.clone(),
                        &next(
                            &fresh["sessionId"],
                            {
                                let mut enabled = request.clone();
                                enabled["preference"]["enabled"] = json!(true);
                                enabled
                            },
                            offset,
                        ),
                    )
                    .unwrap();
                assert_eq!(page["files"], fallback_page["files"]);
                ids.push(page["files"][0]["id"].clone());
            }
            ids.sort_by_key(Value::to_string);
            ids.dedup();
            assert_eq!(ids.len(), 3);

            // Re-evaluating tombstones uses the new target/scope versions. The
            // source count must recover rather than reusing the fallback proof.
            for row in after["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|row| row["state"] == "cleared")
            {
                writer.preferences_put(&json!({"scope":"library","scene":row["scene"],
                    "dimension":row["dimension"],"target":row["target"],"decision":"liked","note":"restored",
                    "expectedVersion":row["version"],"expectedScopeVersion":after["scopeVersion"]})).unwrap();
            }
            request["preference"]["enabled"] = json!(true);
            assert!(service
                .page_shared(
                    shared.clone(),
                    &next(&fresh["sessionId"], request.clone(), 1)
                )
                .is_err());
            let restored = run_with(shared.clone(), &control, &request, |_, _, _| {
                panic!("restoring feedback must reuse the query vector")
            })
            .unwrap();
            assert_eq!(restored["preference"]["explanation"]["kind"], "resolved");
            assert_eq!(restored["preference"]["explanation"]["positive_sources"], 3);
            assert!(service
                .page_shared(shared, &next(&restored["sessionId"], request, 1))
                .is_ok());
        }
    }
    #[test]
    fn experimental_top5_algorithm_is_explicit_and_bound_to_page_request() {
        let ordinary = json!({"query":{"text":"entrance","sort":"relevance"}});
        let mut current = ordinary.clone();
        current["preference"] = json!({"enabled":true,"mode":"continue","scope":"library",
            "scene":"test","dimension":"space"});
        let (_, legacy) = split_request(&current).unwrap();
        assert_eq!(
            legacy.as_ref().unwrap().algorithm.unwrap_or_default(),
            preference_rank::Algorithm::Current
        );
        let mut guarded = current.clone();
        guarded["preference"]["algorithm"] = json!(preference_rank::TOP5_ALGORITHM);
        let (base, selected) = split_request(&guarded).unwrap();
        assert_eq!(base, ordinary);
        assert_eq!(
            selected.as_ref().unwrap().algorithm,
            Some(preference_rank::Algorithm::Top5Guard)
        );
        assert_ne!(preference_key(&legacy), preference_key(&selected));
        guarded["preference"]["enabled"] = json!(false);
        assert!(split_request(&guarded).unwrap().1.is_none());
        guarded["preference"]["enabled"] = json!(true);
        guarded["preference"]["algorithm"] = json!("unrecognized");
        assert!(split_request(&guarded).is_err());
    }
    #[test]
    fn disabled_preference_uses_ordinary_query_and_existing_pages() {
        let (_d, shared) = fixture();
        let control = Control::default();
        let ordinary = request();
        let first = run(shared.clone(), &control, &ordinary).unwrap();
        let mut disabled = ordinary.clone();
        disabled["preference"] = json!({"enabled":false,"scene":"unfinished draft"});
        let second = run(shared.clone(), &control, &disabled).unwrap();
        assert_eq!(first["files"], second["files"]);
        assert_eq!(first["queryFingerprint"], second["queryFingerprint"]);
        let old_page = page(
            &shared.lock().unwrap(),
            &control,
            &next(&first["sessionId"], disabled, 0),
        )
        .unwrap();
        assert_eq!(old_page["files"], first["files"]);
        assert_eq!(ordinary_request(&ordinary).unwrap(), ordinary);
    }

    #[test]
    fn preference_fallback_and_invalid_fields_use_real_query_admission() {
        let (_d, shared) = fixture();
        let control = Control::default();
        let mut enabled = request();
        enabled["query"]["sort"] = json!("relevance");
        enabled["preference"] = json!({"enabled":true,"mode":"continue","scope":"library",
            "scene":"展馆","dimension":"overall"});
        let result = run_with(shared.clone(), &control, &enabled, |_, _, _| {
            panic!("admission must precede encoding")
        })
        .unwrap();
        assert_eq!(result["preference"]["fallbackReason"], "no-visual-results");
        enabled["preference"]["mode"] = json!("cross");
        assert!(
            run_with(shared.clone(), &control, &enabled, |_, _, _| panic!(
                "mode admission"
            ))
            .unwrap_err()
            .starts_with("PREFERENCE_MODE_NOT_READY")
        );
        enabled["preference"]["mode"] = json!("continue");
        for invalid in [
            json!({"enabled":true}),
            json!({"enabled":true,"mode":"continue","scope":"library","projectId":"p","scene":"x","dimension":"overall"}),
            json!({"enabled":true,"mode":"continue","scope":"project","projectId":"","scene":"x","dimension":"overall"}),
            json!({"enabled":"false"}),
            json!({"enabled":false,"vector":[1,2]}),
            json!(null),
        ] {
            enabled["preference"] = invalid;
            assert!(ordinary_request(&enabled)
                .unwrap_err()
                .starts_with("INVALID_INPUT"));
        }
    }

    #[test]
    fn enabling_preference_cannot_reuse_an_ordinary_session() {
        let (_d, shared) = fixture();
        let control = Control::default();
        let ordinary = request();
        let first = run(shared.clone(), &control, &ordinary).unwrap();
        let mut changed = ordinary.clone();
        changed["preference"] = json!({"enabled":true,"mode":"continue","scope":"library",
            "scene":"展馆","dimension":"overall"});
        assert!(page(
            &shared.lock().unwrap(),
            &control,
            &next(&first["sessionId"], changed, 0)
        )
        .unwrap_err()
        .starts_with("VISUAL_STALE"));
        let refreshed = run(shared.clone(), &control, &ordinary).unwrap();
        assert!(page(
            &shared.lock().unwrap(),
            &control,
            &next(&refreshed["sessionId"], ordinary, 0)
        )
        .is_ok());
    }

    #[test]
    fn session_count_eviction_and_bad_page_bounds() {
        let (_d, s) = fixture();
        let c = Control::default();
        let v = request();
        let first = run(s.clone(), &c, &v).unwrap();
        for _ in 0..16 {
            run(s.clone(), &c, &v).unwrap();
        }
        assert_eq!(c.sessions.lock().unwrap().len(), 16);
        assert!(page(
            &s.lock().unwrap(),
            &c,
            &next(&first["sessionId"], v.clone(), 0)
        )
        .is_err());
        let last = run(s.clone(), &c, &v).unwrap();
        let mut p = next(&last["sessionId"], v, 0);
        p["limit"] = json!(101);
        assert!(page(&s.lock().unwrap(), &c, &p).is_err());
        p["limit"] = json!(1);
        p["offset"] = json!(10001);
        assert!(page(&s.lock().unwrap(), &c, &p).is_err());
    }
    fn next(id: &Value, request: Value, offset: usize) -> Value {
        json!({"sessionId":id,"request":request,"offset":offset,"limit":1})
    }
    #[test]
    fn pages_keep_order_and_skip_reencoding() {
        let (d, s) = fixture();
        {
            let mut store = s.lock().unwrap();
            let p = d.path().join("facade-two.png");
            image::RgbImage::new(20, 20).save(&p).unwrap();
            store.add_file(&crate::fsops::inspect(&p).unwrap()).unwrap();
        }
        let c = Control::default();
        let mut v = request();
        v["query"]["limit"] = json!(1);
        let first = run(s.clone(), &c, &v).unwrap();
        assert_eq!(first["total"], 2);
        assert_eq!(first["files"].as_array().unwrap().len(), 1);
        let store = s.lock().unwrap();
        let second = page(&store, &c, &next(&first["sessionId"], v.clone(), 1)).unwrap();
        assert_ne!(first["files"][0]["id"], second["files"][0]["id"]);
        assert_eq!(second["hasMore"], false);
        assert_eq!(
            page(&store, &c, &next(&first["sessionId"], v, 2)).unwrap()["returned"],
            0
        );
    }
    #[test]
    fn filter_cancel_and_cache_change_invalidate_sessions() {
        let (_d, s) = fixture();
        let c = Control::default();
        let v = request();
        let first = run(s.clone(), &c, &v).unwrap();
        let mut changed = v.clone();
        changed["query"]["kinds"] = json!(["pdf"]);
        assert!(page(
            &s.lock().unwrap(),
            &c,
            &next(&first["sessionId"], changed, 0)
        )
        .is_err());
        let second = run(s.clone(), &c, &v).unwrap();
        c.cancel();
        assert!(page(
            &s.lock().unwrap(),
            &c,
            &next(&second["sessionId"], v.clone(), 0)
        )
        .is_err());
        let third = run(s.clone(), &c, &v).unwrap();
        {
            let store = s.lock().unwrap();
            let id: String = store
                .conn
                .query_row("SELECT id FROM files", [], |r| r.get(0))
                .unwrap();
            let p = visual_index::prepare(&store, &id).unwrap();
            let mut a = vec![0.; 512];
            a[0] = 1.;
            visual_index::commit(
                &store,
                &p,
                &json!({"spaceId":visual_host::SPACE,"vector":a}),
                1,
                || true,
            )
            .unwrap();
        }
        assert!(page(&s.lock().unwrap(), &c, &next(&third["sessionId"], v, 0)).is_err());
    }
    #[test]
    fn expiry_and_physical_change_invalidate_sessions() {
        let (d, s) = fixture();
        let c = Control::default();
        let v = request();
        let first = run(s.clone(), &c, &v).unwrap();
        {
            let mut sessions = c.sessions.lock().unwrap();
            sessions
                .get_mut(first["sessionId"].as_str().unwrap())
                .unwrap()
                .created -= 600001;
        }
        assert!(page(
            &s.lock().unwrap(),
            &c,
            &next(&first["sessionId"], v.clone(), 0)
        )
        .is_err());
        let second = run(s.clone(), &c, &v).unwrap();
        std::fs::write(d.path().join("facade.png"), b"changed").unwrap();
        assert!(page(&s.lock().unwrap(), &c, &next(&second["sessionId"], v, 0)).is_err());
    }
    #[test]
    #[ignore = "Explicit self-contained synthetic image and approved runtime only"]
    fn real_text_query_against_image_cache() {
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let qa = if base.ends_with("core-harness") {
            base.join("../../../qa/visual-retrieval")
        } else {
            base.join("../qa/visual-retrieval")
        }
        .canonicalize()
        .unwrap();
        let temp = tempfile::tempdir().unwrap();
        let library = temp.path().join("library");
        let mut store = Store::open(&library).unwrap();
        let source = qa.join("../visual-encoder/private-capability");
        let capability = crate::visual_capability::location(&library);
        let mut pending = vec![source.clone()];
        while let Some(directory) = pending.pop() {
            for entry in std::fs::read_dir(&directory).unwrap() {
                let path = entry.unwrap().path();
                let destination = capability.join(path.strip_prefix(&source).unwrap());
                if path.is_dir() {
                    std::fs::create_dir_all(&destination).unwrap();
                    pending.push(path);
                } else {
                    std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
                    std::fs::copy(path, destination).unwrap();
                }
            }
        }
        let image = temp.path().join("query-fixture.png");
        image::RgbImage::new(20, 20).save(&image).unwrap();
        store
            .add_file(&crate::fsops::inspect(&image).unwrap())
            .unwrap();
        let id: String = store
            .conn
            .query_row("SELECT id FROM files", [], |row| row.get(0))
            .unwrap();
        assert!(visual_index::index_image(&store, &id, 1, || true).unwrap());
        let shared = Arc::new(Mutex::new(store));
        let v = json!({"query":{"text":"白色混凝土建筑外墙","kinds":["image"]},"retrieval":"local","ranking":"rrf"});
        let c = Control::default();
        let result = run(shared.clone(), &c, &v).unwrap();
        let paged = page(
            &shared.lock().unwrap(),
            &c,
            &next(&result["sessionId"], v.clone(), 0),
        )
        .unwrap();
        assert_eq!(paged["files"], result["files"]);
        assert!(result["fallbackReason"].is_null(), "{result}");
        assert!(result["visualCandidates"].as_u64().unwrap() > 0, "{result}");
        assert_eq!(
            result["files"][0]["visualMatch"]["spaceId"],
            visual_host::SPACE
        );
    }
    #[test]
    fn encoder_runs_without_store_lock_and_cached_visual_hit_is_scoped() {
        let (_d, s) = fixture();
        let mut values = vec![0.; 512];
        values[0] = 1.;
        let vector = json!({"spaceId":visual_host::SPACE,"vector":values});
        {
            let store = s.lock().unwrap();
            let id: String = store
                .conn
                .query_row("SELECT id FROM files", [], |r| r.get(0))
                .unwrap();
            let p = visual_index::prepare(&store, &id).unwrap();
            visual_index::commit(&store, &p, &vector, 1, || true).unwrap();
            let cap = visual_capability::location(&store.root);
            std::fs::create_dir_all(&cap).unwrap();
            std::fs::write(cap.join("encoder.manifest.json"), b"mock-presence-only").unwrap();
        }
        let mut v = request();
        v["query"]["text"] = json!("unmatched visual description");
        let c = Control::default();
        let result = run_with(s.clone(), &c, &v, |_, _, _| {
            assert!(s.try_lock().is_ok());
            Ok(vector.clone())
        })
        .unwrap();
        assert_eq!(result["visualCandidates"], 1);
        assert_eq!(result["total"], 1);
        assert_eq!(result["files"][0]["visualMatch"]["score"], 1.);
        c.cancel();
        let repeated =
            run_with(s.clone(), &c, &v, |_, _, _| panic!("exact text must reuse")).unwrap();
        assert_eq!(repeated["textEncodingReused"], true);
        assert_eq!(repeated["files"], result["files"]);
        v["query"]["kinds"] = json!(["pdf"]);
        assert_eq!(
            run_with(s.clone(), &c, &v, |_, _, _| Ok(vector.clone())).unwrap()["total"],
            0
        );
        v["query"]["kinds"] = json!([]);
        v["query"]["text"] = json!("cancel uncached query");
        assert!(run_with(s, &c, &v, |_, _, _| {
            c.cancel();
            Ok(vector)
        })
        .is_err());
    }
    #[test]
    fn text_cache_is_exact_bounded_expiring_and_library_scoped() {
        let c = Control::default();
        let mut vector = vec![0.; 512];
        vector[0] = 1.;
        let value = json!({"spaceId":visual_host::SPACE,"vector":vector});
        let root = std::path::Path::new("library-a");
        let key = text_key(root, "text");
        c.remember_text(key.clone(), value.clone(), 1000).unwrap();
        assert!(c.cached_text(&key, 1001).unwrap().is_some());
        assert_ne!(key, text_key(root, "text "));
        assert_ne!(key, text_key(std::path::Path::new("library-b"), "text"));
        c.cancel();
        assert!(c.cached_text(&key, 1002).unwrap().is_some());
        assert!(c.cached_text(&key, 601000).unwrap().is_none());
        for i in 0..17 {
            c.remember_text(format!("k{i}"), value.clone(), i).unwrap();
        }
        assert_eq!(c.text_vectors.lock().unwrap().len(), 16);
        assert!(c.cached_text("k0", 20).unwrap().is_none());
        assert!(c
            .remember_text("bad".into(), json!({"spaceId":"bad","vector":[]}), 20)
            .is_err());
        assert!(Control::default().cached_text("k16", 20).unwrap().is_none());
    }
    #[test]
    fn preflight_skips_encoder_for_pending_empty_and_oversize_scope() {
        let (d, s) = fixture();
        {
            let store = s.lock().unwrap();
            let cap = visual_capability::location(&store.root);
            std::fs::create_dir_all(&cap).unwrap();
            std::fs::write(cap.join("encoder.manifest.json"), b"presence only").unwrap();
        }
        let c = Control::default();
        let v = request();
        let result = run_with(s.clone(), &c, &v, |_, _, _| {
            panic!("pending scope must not encode")
        })
        .unwrap();
        assert_eq!(result["fallbackReason"], "no-indexed-images");
        assert_eq!(result["total"], 1);
        let mut empty = v.clone();
        empty["query"]["kinds"] = json!(["pdf"]);
        assert_eq!(
            run_with(s.clone(), &c, &empty, |_, _, _| panic!(
                "empty scope must not encode"
            ))
            .unwrap()["fallbackReason"],
            "no-image-candidates"
        );
        {
            let mut store = s.lock().unwrap();
            for i in 0..50 {
                let p = d.path().join(format!("extra-{i}.png"));
                image::RgbImage::new(2, 2).save(&p).unwrap();
                store.add_file(&crate::fsops::inspect(&p).unwrap()).unwrap();
            }
        }
        assert!(run_with(s, &c, &v, |_, _, _| panic!(
            "oversize scope must not encode"
        ))
        .unwrap_err()
        .starts_with("VISUAL_LIMIT"));
    }
    fn fixture() -> (crate::fsops::TmpDir, Arc<Mutex<Store>>) {
        let d = crate::fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let p = d.path().join("facade.png");
        image::RgbImage::new(20, 20).save(&p).unwrap();
        s.add_file(&crate::fsops::inspect(&p).unwrap()).unwrap();
        (d, Arc::new(Mutex::new(s)))
    }
    fn request() -> Value {
        json!({"query":{"text":"facade"},"retrieval":"local","ranking":"rrf"})
    }
    #[test]
    fn missing_capability_keeps_local_results() {
        let (_d, s) = fixture();
        let result = run_with(s, &Control::default(), &request(), |_, _, _| {
            panic!("no encoder")
        })
        .unwrap();
        assert_eq!(result["total"], 1);
        assert_eq!(result["fallbackReason"], "not-installed");
    }
    #[test]
    fn scope_exclusion_and_paging_rejection() {
        let (_d, s) = fixture();
        let mut v = request();
        v["query"]["kinds"] = json!(["pdf"]);
        assert_eq!(run(s.clone(), &Control::default(), &v).unwrap()["total"], 0);
        v["query"]["offset"] = json!(1);
        assert!(run(s, &Control::default(), &v).is_err());
    }
}

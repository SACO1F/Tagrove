//! Explicit saved-region queries. Internal service only, not registered in AppState yet.
use crate::{
    db::Store,
    evidence_refs::{Body, ImageSource, Rect},
    model::*,
    visual_region as region, visual_region_cache as cache,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct Control {
    generation: AtomicU64,
    busy: AtomicBool,
}
impl Control {
    pub(crate) fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }
}
struct Flight<'a>(&'a AtomicBool);
impl Drop for Flight<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    project_id: String,
    reference_ids: Vec<String>,
    text: String,
    #[serde(default = "limit")]
    limit: usize,
}
fn limit() -> usize {
    5
}
struct Saved {
    value: Value,
    source: ImageSource,
    rect: Rect,
}
#[derive(Clone, Debug)]
pub(crate) struct Output {
    pub value: Value,
    created: Instant,
    generation: u64,
    root: std::path::PathBuf,
    library: String,
    project: Value,
    snapshots: Vec<(Value, String)>,
}
fn library(s: &Store) -> Result<String> {
    s.conn
        .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
            r.get(0)
        })
        .map_err(sql_err)
}
fn saved(s: &Store, project: &str, id: &str) -> Result<Saved> {
    let value = crate::evidence_refs::snapshot(&s.conn, id)?;
    if value["projectId"] != project || value["state"] != "active" {
        return Err(err("VISUAL_SCOPE", "区域不在当前项目或已删除"));
    }
    let body: Body =
        serde_json::from_value(value["body"].clone()).map_err(|e| err("INVALID_INPUT", e))?;
    body.check()?;
    s.evidence_current(&body, true)?;
    let Body::Image { source, rect } = body else {
        return Err(err("INVALID_INPUT", "局部查询仅支持图片引用"));
    };
    if crate::projects::member(&s.conn, project, &source.file_id)?.is_none() {
        return Err(err("VISUAL_SCOPE", "图片已不在项目中"));
    }
    Ok(Saved {
        value,
        source,
        rect,
    })
}
fn check(control: &Control, token: u64, deadline: Instant) -> Result<()> {
    if control.generation.load(Ordering::SeqCst) != token {
        return Err(err("VISUAL_CANCELLED", "局部查询已取消"));
    }
    if Instant::now() >= deadline {
        return Err(err("VISUAL_TIMEOUT", "局部查询预算耗尽"));
    }
    Ok(())
}
fn recheck(s: &Store, control: &Control, out: &Output) -> Result<()> {
    if out.created.elapsed() > Duration::from_secs(600) {
        return Err(err("VISUAL_STALE", "局部结果已过期"));
    }
    if control.generation.load(Ordering::SeqCst) != out.generation {
        return Err(err("VISUAL_CANCELLED", "局部结果已失效"));
    }
    if s.root != out.root || library(s)? != out.library {
        return Err(err("VISUAL_CONTEXT", "资料库已变化"));
    }
    let pid = out.project["id"].as_str().unwrap();
    if crate::projects::project(&s.conn, pid)? != out.project {
        return Err(err("VISUAL_STALE", "项目已变化"));
    }
    for (before, digest) in &out.snapshots {
        let current = saved(s, pid, before["id"].as_str().unwrap())?;
        if current.value != *before
            || crate::visual_index::source(s, &current.source.file_id)?.digest != *digest
        {
            return Err(err("VISUAL_STALE", "引用或原图已变化"));
        }
    }
    Ok(())
}
pub(crate) fn resolve(
    s: &Store,
    control: &Control,
    out: &Output,
    reference_id: &str,
) -> Result<Value> {
    recheck(s, control, out)?;
    out.value["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["referenceId"] == reference_id)
        .cloned()
        .ok_or_else(|| err("VISUAL_SCOPE", "引用不在本次返回结果中"))
}
fn run_with(
    shared: Arc<Mutex<Store>>,
    control: &Control,
    input: &Value,
    text_encoder: impl FnOnce(&std::path::Path, &str, &dyn Fn() -> bool) -> Result<Value>,
    image_encoder: impl Fn(
        &Arc<Mutex<Store>>,
        &ImageSource,
        &Rect,
        &dyn Fn() -> bool,
    ) -> Result<(region::Prepared, Value)>,
) -> Result<Output> {
    let request: Request =
        serde_json::from_value(input.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    let unique: std::collections::HashSet<_> = request.reference_ids.iter().collect();
    if request.reference_ids.is_empty()
        || request.reference_ids.len() > 50
        || unique.len() != request.reference_ids.len()
        || request.text.trim().is_empty()
        || request.text.chars().count() > 256
        || !(1..=50).contains(&request.limit)
    {
        return Err(err("INVALID_INPUT", "请选择1至50个不同区域并输入有效描述"));
    }
    if control
        .busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(err("VISUAL_BUSY", "已有局部查询"));
    }
    let _flight = Flight(&control.busy);
    let token = control.generation.fetch_add(1, Ordering::SeqCst) + 1;
    let deadline = Instant::now() + Duration::from_secs(90);
    let current =
        || control.generation.load(Ordering::SeqCst) == token && Instant::now() < deadline;
    let (mut out, candidates, cap) = {
        let s = shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
        let project = crate::projects::project(&s.conn, &request.project_id)?;
        let candidates = request
            .reference_ids
            .iter()
            .map(|id| saved(&s, &request.project_id, id))
            .collect::<Result<Vec<_>>>()?;
        (
            Output {
                value: Value::Null,
                created: Instant::now(),
                generation: token,
                root: s.root.clone(),
                library: library(&s)?,
                project,
                snapshots: vec![],
            },
            candidates,
            crate::visual_capability::location(&s.root),
        )
    };
    check(control, token, deadline)?;
    let text = match text_encoder(&cap, &request.text, &current) {
        Ok(value) => value,
        Err(error) => {
            check(control, token, deadline)?;
            return Err(error);
        }
    };
    let text_bytes = crate::visual_index::vector(&text)?;
    let text: Vec<f32> = text_bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let mut results = vec![];
    for candidate in candidates {
        check(control, token, deadline)?;
        let (prepared, hit) = {
            let s = shared
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
            let prepared = region::prepare(&s, &candidate.source, &candidate.rect)?;
            let hit = cache::lookup(&s, &prepared)?;
            (prepared, hit)
        };
        let (prepared, vector, reused) = if let Some(hit) = hit {
            (prepared, hit, true)
        } else {
            let (p, v) = match image_encoder(&shared, &candidate.source, &candidate.rect, &current)
            {
                Ok(value) => value,
                Err(error) => {
                    check(control, token, deadline)?;
                    return Err(error);
                }
            };
            check(control, token, deadline)?;
            let s = shared
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
            cache::commit(&s, &p, &v)?;
            (p, v, false)
        };
        let bytes = crate::visual_index::vector(&vector)?;
        let score: f64 = bytes
            .chunks_exact(4)
            .zip(&text)
            .map(|(b, q)| f64::from(f32::from_le_bytes(b.try_into().unwrap())) * f64::from(*q))
            .sum();
        results.push(json!({"referenceId":candidate.value["id"],"referenceVersion":candidate.value["version"],"fileId":candidate.source.file_id,"projectId":request.project_id,"rect":candidate.rect,"score":score,"confidence":false,"cacheReused":reused}));
        out.snapshots
            .push((candidate.value, prepared.source_digest));
    }
    results.sort_by(|a, b| {
        b["score"]
            .as_f64()
            .unwrap()
            .total_cmp(&a["score"].as_f64().unwrap())
            .then_with(|| a["referenceId"].as_str().cmp(&b["referenceId"].as_str()))
    });
    let total = results.len();
    results.truncate(request.limit);
    out.value = json!({"results":results,"totalCandidates":total,"returned":results.len(),"thresholdApplied":false,"source":"saved-image-regions"});
    check(control, token, deadline)?;
    recheck(
        &*shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?,
        control,
        &out,
    )?;
    Ok(out)
}
pub(crate) fn run(shared: Arc<Mutex<Store>>, control: &Control, input: &Value) -> Result<Output> {
    run_with(
        shared,
        control,
        input,
        |cap, text, current| crate::visual_host::encode_text(cap, text, 1, current),
        |store, source, rect, current| region::encode(store, source, rect, 1, current),
    )
}

#[derive(Default)]
struct Admission {
    paused: bool,
    stopped: bool,
    inflight: usize,
}
#[derive(Default)]
pub(crate) struct Service {
    control: Control,
    admission: Mutex<Admission>,
    maintenance: Mutex<()>,
    latest: Mutex<Option<(String, Output)>>,
    ready: AtomicBool,
}
struct ServiceFlight<'a>(&'a Service);
impl Drop for ServiceFlight<'_> {
    fn drop(&mut self) {
        if let Ok(mut gate) = self.0.admission.lock() {
            gate.inflight -= 1;
        }
    }
}
impl Service {
    pub(crate) fn status(&self) -> Value {
        match self.admission.lock() {
            Ok(g) => json!({"paused":g.paused,"stopped":g.stopped,"inflight":g.inflight}),
            Err(_) => json!({"paused":true}),
        }
    }
    pub(crate) fn cancel(&self) {
        if let Ok(_gate) = self.admission.lock() {
            self.control.cancel();
            if let Ok(mut last) = self.latest.lock() {
                *last = None;
            }
        }
    }
    fn enter(&self) -> Result<ServiceFlight<'_>> {
        let mut gate = self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?;
        if gate.paused || gate.stopped {
            return Err(err("VISUAL_PAUSED", "区域查询已暂停，请完成维护重试"));
        }
        if gate.inflight > 0 {
            return Err(err("VISUAL_BUSY", "已有区域查询"));
        }
        gate.inflight += 1;
        Ok(ServiceFlight(self))
    }
    pub(crate) fn query(&self, store: Arc<Mutex<Store>>, input: &Value) -> Result<Value> {
        let _flight = self.enter()?;
        let out = run(store, &self.control, input)?;
        let gate = self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?;
        if gate.paused
            || gate.stopped
            || self.control.generation.load(Ordering::SeqCst) != out.generation
        {
            return Err(err("VISUAL_CANCELLED", "区域结果已失效"));
        }
        let id = crate::model::id();
        let mut value = out.value.clone();
        value["sessionId"] = json!(id);
        *self
            .latest
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域结果锁异常"))? = Some((id, out));
        Ok(value)
    }
    pub(crate) fn resolve(&self, store: &Store, input: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Resolve {
            session_id: String,
            reference_id: String,
        }
        let q: Resolve =
            serde_json::from_value(input.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let gate = self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?;
        if gate.paused || gate.stopped {
            return Err(err("VISUAL_PAUSED", "区域查询已暂停"));
        }
        let latest = self
            .latest
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域结果锁异常"))?;
        let (id, out) = latest
            .as_ref()
            .ok_or_else(|| err("VISUAL_STALE", "请重新查询区域"))?;
        if id != &q.session_id {
            return Err(err("VISUAL_STALE", "区域查询已更新"));
        }
        let out = out.clone();
        drop(latest);
        drop(gate);
        resolve(store, &self.control, &out, &q.reference_id)
    }
    fn drain(&self, timeout: Duration) -> Result<()> {
        {
            let mut gate = self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?;
            gate.paused = true;
            self.control.cancel();
            *self
                .latest
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "区域结果锁异常"))? = None;
        }
        let until = Instant::now() + timeout;
        loop {
            if self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?
                .inflight
                == 0
            {
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(err("VISUAL_TIMEOUT", "等待区域查询释放超时，保持暂停"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    pub(crate) fn maintain<T>(
        &self,
        timeout: Duration,
        action: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let _maintenance = self
            .maintenance
            .try_lock()
            .map_err(|_| err("VISUAL_BUSY", "区域维护中"))?;
        self.drain(timeout)?;
        let value = action()?;
        self.admission
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?
            .paused = false;
        Ok(value)
    }
    pub(crate) fn shutdown(&self, timeout: Duration) -> Result<()> {
        let _maintenance = self
            .maintenance
            .try_lock()
            .map_err(|_| err("VISUAL_BUSY", "区域维护中"))?;
        self.admission
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "区域状态锁异常"))?
            .stopped = true;
        self.drain(timeout)?;
        self.ready.store(true, Ordering::SeqCst);
        Ok(())
    }
    pub(crate) fn exit_ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (
        tempfile::TempDir,
        Arc<Mutex<Store>>,
        Value,
        std::path::PathBuf,
    ) {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("source.png");
        image::RgbImage::new(8, 4).save(&path).unwrap();
        let mut s = Store::open(&t.path().join("library")).unwrap();
        s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let fid: String = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let f = s.file_metadata(&fid).unwrap();
        let project = s
            .projects_mutate("projects.create", &json!({"name":"regions"}))
            .unwrap()["project"]
            .clone();
        s.projects_mutate("projects.members.put",&json!({"projectId":project["id"],"fileId":fid,"expectedVersion":1,"expectedMemberVersion":0,"intent":"test","state":"reference"})).unwrap();
        let mut ids = vec![];
        for x in [0., 0.5] {
            let saved=s.evidence_mutate("evidence.create",&json!({"projectId":project["id"],"body":{"kind":"image","source":{"fileId":fid,"revision":f.revision,"identity":f.identity},"rect":{"x":x,"y":0.,"width":0.5,"height":1.}}})).unwrap();
            ids.push(saved["ref"]["id"].clone());
        }
        (
            t,
            Arc::new(Mutex::new(s)),
            json!({"projectId":project["id"],"referenceIds":ids,"text":"窗户"}),
            path,
        )
    }
    fn vector() -> Value {
        let mut a = vec![0.; 512];
        a[0] = 1.;
        json!({"spaceId":crate::visual_host::SPACE,"vector":a})
    }
    fn encode(
        s: &Arc<Mutex<Store>>,
        source: &ImageSource,
        rect: &Rect,
    ) -> Result<(region::Prepared, Value)> {
        Ok((region::prepare(&s.lock().unwrap(), source, rect)?, vector()))
    }
    #[test]
    fn saved_regions_rank_cache_and_resolve_without_holding_store_during_models() {
        let (_t, s, req, _) = fixture();
        let c = Control::default();
        let calls = std::cell::Cell::new(0);
        let out = run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| {
                assert!(s.try_lock().is_ok());
                Ok(vector())
            },
            |s, source, rect, _| {
                calls.set(calls.get() + 1);
                encode(s, source, rect)
            },
        )
        .unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(out.value["returned"], 2);
        assert_eq!(out.value["thresholdApplied"], false);
        let rid = out.value["results"][0]["referenceId"].as_str().unwrap();
        assert!(resolve(&s.lock().unwrap(), &c, &out, rid).is_ok());
        let next = run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| Ok(vector()),
            |_, _, _, _| panic!("must reuse both regions"),
        )
        .unwrap();
        assert!(next.value["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["cacheReused"] == true));
        assert!(resolve(&s.lock().unwrap(), &c, &out, rid).is_err());
    }
    #[test]
    fn invalid_and_cross_project_scope_never_start_models() {
        let (_t, s, req, _) = fixture();
        let c = Control::default();
        for case in 0..6 {
            let mut bad = req.clone();
            match case {
                0 => bad["limit"] = json!(0),
                1 => bad["referenceIds"] = json!([req["referenceIds"][0], req["referenceIds"][0]]),
                2 => bad["referenceIds"] = json!([]),
                3 => bad["path"] = json!("untrusted"),
                4 => bad["referenceIds"] = json!(vec!["id"; 51]),
                _ => bad["text"] = json!(" "),
            }
            assert!(run_with(
                s.clone(),
                &c,
                &bad,
                |_, _, _| panic!("no model"),
                |_, _, _, _| panic!("no model")
            )
            .is_err());
        }
        let other = s
            .lock()
            .unwrap()
            .projects_mutate("projects.create", &json!({"name":"other"}))
            .unwrap()["project"]
            .clone();
        let mut bad = req;
        bad["projectId"] = other["id"].clone();
        assert!(run_with(
            s,
            &c,
            &bad,
            |_, _, _| panic!("no model"),
            |_, _, _, _| panic!("no model")
        )
        .is_err());
    }
    #[test]
    fn cancellation_and_encoder_failure_are_not_successes() {
        let (_t, s, req, _) = fixture();
        let c = Control::default();
        assert!(run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| {
                c.cancel();
                Ok(vector())
            },
            |_, _, _, _| panic!("cancelled")
        )
        .unwrap_err()
        .contains("VISUAL_CANCELLED"));
        assert!(run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| Err(err("VISUAL_EOF", "injected")),
            |_, _, _, _| panic!("failed text")
        )
        .unwrap_err()
        .contains("VISUAL_EOF"));
        let out = run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| Ok(vector()),
            |s, source, rect, _| encode(s, source, rect),
        )
        .unwrap();
        c.cancel();
        assert!(resolve(
            &s.lock().unwrap(),
            &c,
            &out,
            out.value["results"][0]["referenceId"].as_str().unwrap()
        )
        .is_err());
    }
    #[test]
    fn reference_change_during_encoding_rejects_publication() {
        let (_t, s, req, _) = fixture();
        let c = Control::default();
        let changed = std::cell::Cell::new(false);
        let result = run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| Ok(vector()),
            |s, source, rect, _| {
                let encoded = encode(s, source, rect)?;
                if !changed.replace(true) {
                    s.lock()
                        .unwrap()
                        .conn
                        .execute("UPDATE evidence_refs SET version=version+1", [])
                        .unwrap();
                }
                Ok(encoded)
            },
        );
        assert!(result.unwrap_err().contains("VISUAL_STALE"));
    }
    #[test]
    fn source_changes_and_expired_results_cannot_resolve() {
        let (_t, s, req, path) = fixture();
        let c = Control::default();
        let mut out = run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| Ok(vector()),
            |s, source, rect, _| encode(s, source, rect),
        )
        .unwrap();
        let id = out.value["results"][0]["referenceId"]
            .as_str()
            .unwrap()
            .to_owned();
        out.created -= Duration::from_secs(601);
        assert!(resolve(&s.lock().unwrap(), &c, &out, &id).is_err());
        out.created = Instant::now();
        std::fs::write(path, b"changed").unwrap();
        assert!(resolve(&s.lock().unwrap(), &c, &out, &id).is_err());
    }
    #[test]
    fn busy_query_and_removed_membership_are_rejected() {
        let (_t, s, req, _) = fixture();
        let c = Control::default();
        let out = run_with(
            s.clone(),
            &c,
            &req,
            |_, _, _| {
                assert!(run_with(
                    s.clone(),
                    &c,
                    &req,
                    |_, _, _| panic!("busy"),
                    |_, _, _, _| panic!("busy")
                )
                .unwrap_err()
                .contains("VISUAL_BUSY"));
                Ok(vector())
            },
            |s, source, rect, _| encode(s, source, rect),
        )
        .unwrap();
        s.lock()
            .unwrap()
            .conn
            .execute("DELETE FROM project_files", [])
            .unwrap();
        assert!(resolve(
            &s.lock().unwrap(),
            &c,
            &out,
            out.value["results"][0]["referenceId"].as_str().unwrap()
        )
        .is_err());
    }
    #[test]
    fn service_maintenance_timeout_and_failure_stay_paused_until_retry() {
        let service = Service::default();
        let flight = service.enter().unwrap();
        let called = std::cell::Cell::new(false);
        assert!(service
            .maintain(Duration::from_millis(1), || {
                called.set(true);
                Ok(())
            })
            .is_err());
        assert!(!called.get());
        assert!(service.enter().is_err());
        drop(flight);
        assert!(service
            .maintain(Duration::from_secs(1), || Err::<(), _>(err(
                "TEST", "failed"
            )))
            .is_err());
        assert!(service.enter().is_err());
        service.maintain(Duration::from_secs(1), || Ok(())).unwrap();
        assert!(service.enter().is_ok());
    }
    #[test]
    fn service_shutdown_waits_and_never_reopens_admission() {
        let service = Service::default();
        let flight = service.enter().unwrap();
        assert!(service.shutdown(Duration::from_millis(1)).is_err());
        assert!(!service.exit_ready());
        drop(flight);
        service.shutdown(Duration::from_secs(1)).unwrap();
        assert!(service.exit_ready());
        assert!(service.enter().is_err());
    }
}

//! Single-flight background image task. The gate serializes cancellation with commit.
use crate::{db::Store, model::*, visual_capability, visual_host, visual_index};
use serde_json::{json, Value};
use std::collections::{HashSet, VecDeque};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
#[derive(Default)]
struct State {
    file_id: String,
    state: String,
    error: String,
    pending: VecDeque<String>,
    failures: Vec<String>,
    total: usize,
    completed: usize,
    written: usize,
    cached: usize,
}
#[derive(Default)]
pub struct Control {
    pub busy: AtomicBool,
    epoch: AtomicU64,
    gate: Mutex<State>,
}
impl Control {
    pub fn shutdown(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    pub fn status(&self) -> Result<Value> {
        let s = self
            .gate
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "任务锁异常"))?;
        Ok(
            json!({"busy":self.busy.load(Ordering::SeqCst),"generation":self.epoch.load(Ordering::SeqCst),"fileId":s.file_id,"state":if s.state.is_empty(){"idle"}else{&s.state},"error":s.error,"persistent":false,"total":s.total,"completed":s.completed,"written":s.written,"cached":s.cached,"failed":s.failures.len(),"remaining":s.pending.len(),"failedIds":s.failures}),
        )
    }
    pub fn stop(&self, paused: bool) -> Result<Value> {
        let mut s = self
            .gate
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "任务锁异常"))?;
        self.epoch.fetch_add(1, Ordering::SeqCst);
        s.state = if paused { "paused" } else { "cancelled" }.into();
        s.error.clear();
        drop(s);
        self.status()
    }
}
fn execute(
    shared: &Arc<Mutex<Store>>,
    control: &Arc<Control>,
    id: &str,
    generation: u64,
    encode: impl FnOnce(&std::path::Path, &[u8], &dyn Fn() -> bool) -> Result<Value>,
) -> Result<bool> {
    let alive = || control.epoch.load(Ordering::SeqCst) == generation;
    let (prepared, cap) = {
        let s = shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
        (
            visual_index::prepare(&s, id)?,
            visual_capability::location(&s.root),
        )
    };
    if !alive() {
        return Err(err("VISUAL_CANCELLED", "任务已取消"));
    }
    if prepared.cached {
        return Ok(false);
    }
    let png = visual_index::input(&prepared)?;
    if !alive() {
        return Err(err("VISUAL_CANCELLED", "任务已取消"));
    }
    let result = encode(&cap, &png, &alive)?;
    let _gate = control
        .gate
        .lock()
        .map_err(|_| err("VISUAL_BUSY", "任务锁异常"))?;
    if !alive() {
        return Err(err("VISUAL_CANCELLED", "任务已取消"));
    }
    let s = shared
        .lock()
        .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
    visual_index::commit(&s, &prepared, &result, generation as i64, alive)
}
pub fn start(shared: Arc<Mutex<Store>>, control: Arc<Control>, id: String) -> Result<Value> {
    start_many(shared, control, vec![id])
}
pub fn start_many(
    shared: Arc<Mutex<Store>>,
    control: Arc<Control>,
    ids: Vec<String>,
) -> Result<Value> {
    validate_ids(&ids)?;
    let generation = {
        let mut s = control
            .gate
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "任务锁异常"))?;
        if control.busy.load(Ordering::SeqCst) {
            return Err(err("VISUAL_BUSY", "请等待前一个视觉任务退出"));
        }
        let g = control.epoch.fetch_add(1, Ordering::SeqCst) + 1;
        control.busy.store(true, Ordering::SeqCst);
        s.file_id = ids[0].clone();
        s.pending = ids.into();
        s.failures.clear();
        s.total = s.pending.len();
        s.completed = 0;
        s.written = 0;
        s.cached = 0;
        s.state = "running".into();
        s.error.clear();
        g
    };
    let c = control.clone();
    std::thread::spawn(move || {
        loop {
            let id = {
                let mut s = match c.gate.lock() {
                    Ok(s) => s,
                    Err(_) => break,
                };
                if c.epoch.load(Ordering::SeqCst) != generation {
                    break;
                }
                let Some(id) = s.pending.front().cloned() else {
                    break;
                };
                s.file_id = id.clone();
                id
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                execute(&shared, &c, &id, generation, |cap, png, current| {
                    visual_host::encode_image(cap, png, generation as i64, current)
                })
            }))
            .unwrap_or_else(|_| Err(err("VISUAL_WORKER_FAILED", "视觉任务异常退出")));
            let mut s = match c.gate.lock() {
                Ok(s) => s,
                Err(_) => break,
            };
            if c.epoch.load(Ordering::SeqCst) != generation {
                break;
            }
            s.pending.pop_front();
            s.completed += 1;
            match result {
                Ok(true) => s.written += 1,
                Ok(false) => s.cached += 1,
                Err(e) => {
                    s.failures.push(id);
                    s.error = e;
                }
            }
        }
        if let Ok(mut s) = c.gate.lock() {
            if c.epoch.load(Ordering::SeqCst) == generation {
                s.state = if !s.failures.is_empty() {
                    if s.total == 1 {
                        "failed"
                    } else {
                        "completed_with_errors"
                    }
                } else if s.total == 1 && s.cached == 1 {
                    "cached"
                } else {
                    "succeeded"
                }
                .into();
            }
            c.busy.store(false, Ordering::SeqCst);
        }
    });
    control.status()
}
pub fn resume(shared: Arc<Mutex<Store>>, control: Arc<Control>) -> Result<Value> {
    let ids = {
        let s = control
            .gate
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "任务锁异常"))?;
        if !["paused", "cancelled", "failed", "completed_with_errors"].contains(&s.state.as_str()) {
            return Err(err("VISUAL_STATE", "没有可恢复的任务"));
        }
        if !s.pending.is_empty() {
            s.pending.iter().cloned().collect()
        } else if !s.failures.is_empty() {
            s.failures.clone()
        } else {
            vec![s.file_id.clone()]
        }
    };
    start_many(shared, control, ids)
}
fn validate_ids(ids: &[String]) -> Result<()> {
    let mut unique = HashSet::new();
    if ids.is_empty()
        || ids.len() > 50
        || ids
            .iter()
            .any(|id| id.is_empty() || id.len() > 128 || !unique.insert(id))
    {
        return Err(err("INVALID_INPUT", "每批选择 1～50 个不同图片 ID"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_bounds_reject_duplicates_and_overflow() {
        assert!(validate_ids(&[]).is_err());
        assert!(validate_ids(&vec!["x".into(); 51]).is_err());
        assert!(validate_ids(&["x".into(), "x".into()]).is_err());
        assert!(validate_ids(&["a".into(), "b".into()]).is_ok());
    }
    #[test]
    fn batch_cache_and_error_accounting() {
        let (_d, s, id) = fixture();
        {
            let store = s.lock().unwrap();
            let p = visual_index::prepare(&store, &id).unwrap();
            visual_index::commit(&store, &p, &output(), 0, || true).unwrap();
        }
        let c = Arc::new(Control::default());
        start_many(s, c.clone(), vec![id, "missing-id".into()]).unwrap();
        let start = std::time::Instant::now();
        while c.busy.load(Ordering::SeqCst) {
            assert!(start.elapsed() < std::time::Duration::from_secs(5));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let result = c.status().unwrap();
        assert_eq!(result["total"], 2);
        assert_eq!(result["completed"], 2);
        assert_eq!(result["cached"], 1);
        assert_eq!(result["failed"], 1);
        assert_eq!(result["remaining"], 0);
        assert_eq!(result["state"], "completed_with_errors");
    }
    fn fixture() -> (crate::fsops::TmpDir, Arc<Mutex<Store>>, String) {
        let d = crate::fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let p = d.path().join("task.png");
        image::RgbImage::new(20, 20).save(&p).unwrap();
        s.add_file(&crate::fsops::inspect(&p).unwrap()).unwrap();
        let id = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        (d, Arc::new(Mutex::new(s)), id)
    }
    fn output() -> Value {
        let mut v = vec![0.; 512];
        v[0] = 1.;
        json!({"spaceId":visual_host::SPACE,"vector":v})
    }
    #[test]
    #[ignore = "Explicit approved qa runtime and isolated background task only"]
    fn real_background_pause_resume_cache() {
        use std::{
            fs,
            path::PathBuf,
            time::{Duration, Instant},
        };
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let qa = if base.ends_with("core-harness") {
            base.join("../../../qa")
        } else {
            base.join("../qa")
        }
        .canonicalize()
        .unwrap();
        let root = qa.join(format!("visual-retrieval/task-{}", crate::model::id()));
        fs::create_dir(&root).unwrap();
        let original = qa.join("visual-encoder/private-capability");
        let target = visual_capability::location(&root);
        fs::create_dir_all(&target).unwrap();
        let mut pending = vec![original.clone()];
        while let Some(dir) = pending.pop() {
            for item in fs::read_dir(dir).unwrap() {
                let p = item.unwrap().path();
                let dest = target.join(p.strip_prefix(&original).unwrap());
                if p.is_dir() {
                    fs::create_dir_all(&dest).unwrap();
                    pending.push(p);
                } else {
                    fs::hard_link(&p, &dest).unwrap();
                }
            }
        }
        let mut store = Store::open(&root).unwrap();
        let image = root.join("task.png");
        image::RgbImage::new(20, 20).save(&image).unwrap();
        store
            .add_file(&crate::fsops::inspect(&image).unwrap())
            .unwrap();
        let id: String = store
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let shared = Arc::new(Mutex::new(store));
        let c = Arc::new(Control::default());
        let wait = |c: &Arc<Control>| {
            let start = Instant::now();
            while c.busy.load(Ordering::SeqCst) {
                if start.elapsed() > Duration::from_secs(120) {
                    c.stop(false).unwrap();
                    panic!("background task timed out");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        start(shared.clone(), c.clone(), id.clone()).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        c.stop(true).unwrap();
        wait(&c);
        assert_eq!(c.status().unwrap()["state"], "paused");
        resume(shared.clone(), c.clone()).unwrap();
        wait(&c);
        assert_eq!(
            c.status().unwrap()["state"],
            "succeeded",
            "{}",
            c.status().unwrap()
        );
        start(shared, c.clone(), id).unwrap();
        wait(&c);
        assert_eq!(c.status().unwrap()["state"], "cached");
        println!("isolated task root: {}", root.display());
    }
    #[test]
    fn inference_releases_store_lock_and_commit_reuses() {
        let (_d, s, id) = fixture();
        let c = Arc::new(Control::default());
        assert!(execute(&s, &c, &id, 0, |_, _, _| {
            assert!(s.try_lock().is_ok());
            Ok(output())
        })
        .unwrap());
        assert!(!execute(&s, &c, &id, 0, |_, _, _| panic!("must reuse")).unwrap());
    }
    #[test]
    fn pause_during_inference_blocks_commit() {
        let (_d, s, id) = fixture();
        let c = Arc::new(Control::default());
        assert!(execute(&s, &c, &id, 0, |_, _, _| {
            c.stop(true)?;
            Ok(output())
        })
        .is_err());
        assert_eq!(c.status().unwrap()["state"], "paused");
        assert!(execute(&s, &c, &id, 1, |_, _, _| Ok(output())).unwrap());
    }
    #[test]
    fn busy_and_invalid_resume_are_rejected() {
        let (_d, s, id) = fixture();
        let c = Arc::new(Control::default());
        assert!(resume(s.clone(), c.clone()).is_err());
        c.busy.store(true, Ordering::SeqCst);
        assert!(start(s, c, id).is_err());
    }
}

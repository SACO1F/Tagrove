//! Application query routing. Session registration remains disabled by contract.
#[cfg(windows)]
use crate::visual_runner_control::Controller;
use crate::{db::Store, model::*, visual_query};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
#[cfg(windows)]
struct Active {
    root: std::path::PathBuf,
    library_id: String,
    controller: Arc<Controller>,
}
#[cfg(windows)]
impl Active {
    fn check(&self, s: &Store) -> Result<()> {
        let id: String = s
            .conn
            .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                r.get(0)
            })
            .map_err(sql_err)?;
        if s.root
            .canonicalize()
            .map_err(|e| err("VISUAL_CONTEXT", e))?
            != self.root
            || id != self.library_id
        {
            return Err(err("VISUAL_CONTEXT", "查询资料库身份不符"));
        }
        Ok(())
    }
}
#[derive(Default)]
struct Admission {
    generation: u64,
    paused: bool,
    stopped: bool,
    inflight: usize,
    retiring: Option<std::sync::mpsc::Receiver<()>>,
    error: Option<String>,
    #[cfg(windows)]
    active: Option<Arc<Active>>,
}
pub(crate) struct Service {
    control: Arc<visual_query::Control>,
    admission: Mutex<Admission>,
    maintenance: Mutex<()>,
    exit_ready: std::sync::atomic::AtomicBool,
}
impl Service {
    pub(crate) fn new(control: Arc<visual_query::Control>) -> Self {
        Self {
            control,
            admission: Mutex::new(Admission::default()),
            maintenance: Mutex::new(()),
            exit_ready: std::sync::atomic::AtomicBool::new(false),
        }
    }
    fn enter(&self) -> Result<(u64, Flight<'_>)> {
        let mut g = self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
        if g.paused || g.stopped {
            return Err(err("VISUAL_PAUSED", "查询维护中，请完成维护重试"));
        }
        g.inflight += 1;
        Ok((g.generation, Flight(self)))
    }
    pub(crate) fn status(&self) -> Value {
        match self.admission.lock() {
            Ok(g) => {
                #[cfg(windows)]
                let enabled = g.active.is_some();
                #[cfg(not(windows))]
                let enabled = false;
                serde_json::json!({"enabled":enabled,"paused":g.paused,"stopped":g.stopped,"inflight":g.inflight,"releasing":g.retiring.is_some(),"error":g.error})
            }
            Err(_) => serde_json::json!({"paused":true,"error":"查询状态锁异常"}),
        }
    }
    fn pause_release(&self, timeout: Duration) -> Result<()> {
        let deadline = Instant::now() + timeout;
        {
            let mut g = self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
            g.paused = true;
            g.generation = g.generation.wrapping_add(1);
            self.control.cancel();
            #[cfg(windows)]
            if let Some(a) = &g.active {
                a.controller.invalidate();
            }
        }
        loop {
            let mut g = self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
            if g.inflight == 0 {
                #[cfg(windows)]
                if g.retiring.is_none() && g.active.is_some() {
                    let (give, take) = std::sync::mpsc::sync_channel::<Arc<Active>>(1);
                    let (tx, rx) = std::sync::mpsc::sync_channel(1);
                    // Start the worker before moving ownership: spawn failure leaves
                    // the actor in admission, avoiding synchronous Drop under this lock.
                    std::thread::Builder::new()
                        .name("visual-release".into())
                        .spawn(move || {
                            if let Ok(active) = take.recv() {
                                drop(active);
                                let _ = tx.send(());
                            }
                        })
                        .map_err(|e| err("VISUAL_CLOSE", e))?;
                    let active = g.active.take().unwrap();
                    give.send(active)
                        .map_err(|_| err("VISUAL_CLOSE", "回收交接失败"))?;
                    g.retiring = Some(rx);
                }
                let finished = match &g.retiring {
                    None => true,
                    Some(rx) => match rx.try_recv() {
                        Ok(()) => true,
                        Err(std::sync::mpsc::TryRecvError::Empty) => false,
                        Err(_) => return Err(err("VISUAL_CLOSE", "资源回收线程异常")),
                    },
                };
                if finished {
                    g.retiring = None;
                    drop(g);
                    self.control.reset_after_maintenance()?;
                    return Ok(());
                }
            }
            drop(g);
            if Instant::now() >= deadline {
                return Err(err("VISUAL_TIMEOUT", "等待查询资源释放超时，保持暂停"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn remember_failure<T>(&self, result: Result<T>) -> Result<T> {
        if let Err(e) = &result {
            if let Ok(mut g) = self.admission.lock() {
                g.error = Some(e.clone());
            }
        }
        result
    }
    pub(crate) fn maintain<T>(
        &self,
        timeout: Duration,
        action: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let _maintenance = self
            .maintenance
            .try_lock()
            .map_err(|_| err("VISUAL_BUSY", "其他查询维护正在进行"))?;
        let result = (|| {
            if self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "查询状态异常"))?
                .stopped
            {
                return Err(err("VISUAL_CLOSED", "查询服务已停止"));
            }
            self.pause_release(timeout)?;
            let value = action()?;
            let mut g = self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "查询状态异常"))?;
            g.error = None;
            g.paused = false;
            Ok(value)
        })();
        self.remember_failure(result)
    }
    pub(crate) fn shutdown(&self, timeout: Duration) -> Result<()> {
        let _maintenance = self
            .maintenance
            .try_lock()
            .map_err(|_| err("VISUAL_BUSY", "请等待查询维护结束"))?;
        self.admission
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "查询状态异常"))?
            .stopped = true;
        let result = self.pause_release(timeout);
        if result.is_ok() {
            self.exit_ready
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
        self.remember_failure(result)
    }
    pub(crate) fn exit_ready(&self) -> bool {
        self.exit_ready.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub(crate) fn cancel(&self) {
        #[cfg(windows)]
        if let Ok(mut gate) = self.admission.lock() {
            gate.generation = gate.generation.wrapping_add(1);
            self.control.cancel();
            if let Some(active) = &gate.active {
                active.controller.invalidate();
            }
            return;
        }
        self.control.cancel();
    }
    pub(crate) fn enable(&self, shared: &Arc<Mutex<Store>>) -> Result<()> {
        #[cfg(not(windows))]
        {
            let _ = shared;
            return Err(err("VISUAL_DISABLED", "当前平台不支持会话复用"));
        }
        #[cfg(windows)]
        {
            let _maintenance = self
                .maintenance
                .try_lock()
                .map_err(|_| err("VISUAL_BUSY", "查询维护中"))?;
            let result = (|| {
                if self
                    .admission
                    .lock()
                    .map_err(|_| err("VISUAL_BUSY", "状态异常"))?
                    .stopped
                {
                    return Err(err("VISUAL_CLOSED", "查询服务已停止"));
                }
                self.pause_release(Duration::from_secs(15))?;
                let (root, library_id) = {
                    let store = shared
                        .lock()
                        .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
                    let id: String = store
                        .conn
                        .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                            r.get(0)
                        })
                        .map_err(sql_err)?;
                    (
                        store
                            .root
                            .canonicalize()
                            .map_err(|e| err("VISUAL_CONTEXT", e))?,
                        id,
                    )
                };
                let controller = crate::visual_runner_runtime::prepare(&root)?;
                let store = shared
                    .lock()
                    .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
                let current: String = store
                    .conn
                    .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                        r.get(0)
                    })
                    .map_err(sql_err)?;
                if current != library_id
                    || store
                        .root
                        .canonicalize()
                        .map_err(|e| err("VISUAL_CONTEXT", e))?
                        != root
                {
                    return Err(err("VISUAL_CONTEXT", "启用期间资料库变化"));
                }
                let mut gate = self
                    .admission
                    .lock()
                    .map_err(|_| err("VISUAL_BUSY", "状态异常"))?;
                gate.active = Some(Arc::new(Active {
                    root,
                    library_id,
                    controller: Arc::new(controller),
                }));
                gate.paused = false;
                gate.error = None;
                Ok(())
            })();
            self.remember_failure(result)
        }
    }
    #[cfg(all(test, windows))]
    fn attach(&self, store: &Store, controller: Controller) -> Result<()> {
        let active = Arc::new(Active {
            root: store
                .root
                .canonicalize()
                .map_err(|e| err("VISUAL_CONTEXT", e))?,
            library_id: store
                .conn
                .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                    r.get(0)
                })
                .map_err(sql_err)?,
            controller: Arc::new(controller),
        });
        let mut gate = self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
        // Replacement requires R04's drain/release path, never drop an old actor under this lock.
        if gate.paused || gate.stopped || gate.active.is_some() {
            return Err(err("VISUAL_BUSY", "请先完成旧会话维护"));
        }
        self.control.cancel();
        gate.generation = gate.generation.wrapping_add(1);
        gate.active = Some(active);
        Ok(())
    }
    pub(crate) fn run(&self, shared: Arc<Mutex<Store>>, request: &Value) -> Result<Value> {
        let (ticket, _flight) = self.enter()?;
        #[cfg(not(windows))]
        {
            visual_query::run(shared, &self.control, request)
        }
        #[cfg(windows)]
        {
            let deadline = Instant::now() + Duration::from_secs(90);
            let active = {
                let gate = self
                    .admission
                    .lock()
                    .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
                gate.active.clone()
            };
            let value = if let Some(active) = active {
                active.check(
                    &*shared
                        .lock()
                        .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?,
                )?;
                visual_query::run_with_policy(
                    shared,
                    &self.control,
                    request,
                    true,
                    |_, text, current| {
                        let current = || {
                            current() && self.admission.lock().is_ok_and(|g| g.generation == ticket)
                        };
                        if !current() {
                            return Err(err("VISUAL_CANCELLED", "查询已取消"));
                        }
                        active
                            .controller
                            .submit_until(text, deadline)?
                            .wait_current(
                                deadline.saturating_duration_since(Instant::now()),
                                &current,
                            )
                    },
                )?
            } else {
                visual_query::run(shared, &self.control, request)?
            };
            let gate = self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
            if gate.generation != ticket {
                return Err(err("VISUAL_CANCELLED", "查询已取消"));
            }
            if gate.active.is_some() && Instant::now() >= deadline {
                return Err(err("VISUAL_TIMEOUT", "查询预算已耗尽"));
            }
            Ok(value)
        }
    }
    pub(crate) fn page(&self, store: &Store, request: &Value) -> Result<Value> {
        let (ticket, _flight) = self.enter()?;
        #[cfg(windows)]
        {
            let gate = self
                .admission
                .lock()
                .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?;
            if let Some(a) = &gate.active {
                a.check(store)?;
            }
        }
        let value = visual_query::page(store, &self.control, request)?;
        #[cfg(windows)]
        if self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?
            .generation
            != ticket
        {
            return Err(err("VISUAL_STALE", "分页已失效"));
        }
        Ok(value)
    }
    pub(crate) fn page_shared(&self, shared: Arc<Mutex<Store>>, request: &Value) -> Result<Value> {
        let (ticket, _flight) = self.enter()?;
        let value = {
            let store = shared
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
            self.page(&store, request)?
        };
        let value = visual_query::validate_preference_page(shared, &self.control, request, value)?;
        if self
            .admission
            .lock()
            .map_err(|_| err("VISUAL_BUSY", "查询接收锁异常"))?
            .generation
            != ticket
        {
            return Err(err("VISUAL_STALE", "分页已失效"));
        }
        Ok(value)
    }
}
struct Flight<'a>(&'a Service);
impl Drop for Flight<'_> {
    fn drop(&mut self) {
        if let Ok(mut g) = self.0.admission.lock() {
            g.inflight -= 1;
        }
    }
}
#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::visual_runner_control::Runner;
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    fn fixture() -> (tempfile::TempDir, Arc<Mutex<Store>>) {
        let t = tempfile::tempdir().unwrap();
        let mut s = Store::open(&t.path().join("library")).unwrap();
        let path = t.path().join("image.png");
        image::RgbImage::new(8, 8).save(&path).unwrap();
        s.add_file(&crate::fsops::inspect(&path).unwrap()).unwrap();
        let id: String = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let p = crate::visual_index::prepare(&s, &id).unwrap();
        crate::visual_index::commit(&s, &p, &vector(), 1, || true).unwrap();
        let cap = crate::visual_capability::location(&s.root);
        std::fs::create_dir_all(&cap).unwrap();
        std::fs::write(cap.join("encoder.manifest.json"), b"presence only").unwrap();
        (t, Arc::new(Mutex::new(s)))
    }
    fn vector() -> Value {
        let mut a = vec![0.; 512];
        a[0] = 1.;
        json!({"spaceId":crate::visual_host::SPACE,"vector":a})
    }
    fn request() -> Value {
        json!({"query":{"text":"建筑"},"retrieval":"local","ranking":"rrf"})
    }
    struct Unit;
    impl Runner for Unit {
        fn usable(&mut self) -> bool {
            true
        }
        fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
            Ok(vector())
        }
    }
    fn controller() -> Controller {
        Controller::new_budgeted(|_, _, _| Ok(Box::new(Unit)))
    }
    #[test]
    fn default_registration_is_disabled_and_legacy_fallback_remains() {
        let (_t, s) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        assert_eq!(service.status()["enabled"], false);
        assert!(service.admission.lock().unwrap().active.is_none());
        let value = service.run(s, &request()).unwrap();
        assert!(value["fallbackReason"].is_string());
    }
    #[test]
    fn routed_session_cache_page_cancel_and_context_check() {
        let (_t, s) = fixture();
        let (_u, other) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        service.attach(&s.lock().unwrap(), controller()).unwrap();
        let first = service.run(s.clone(), &request()).unwrap();
        assert_eq!(first["textEncodingReused"], false);
        assert_eq!(
            service.run(s.clone(), &request()).unwrap()["textEncodingReused"],
            true
        );
        let page = json!({"sessionId":first["sessionId"],"request":request(),"offset":0,"limit":1});
        service.page(&s.lock().unwrap(), &page).unwrap();
        assert!(service.run(other, &request()).is_err());
        service.cancel();
        assert!(service.page(&s.lock().unwrap(), &page).is_err());
    }
    #[test]
    fn cancellation_does_not_wait_for_encoding_or_hold_store_lock() {
        let (_t, s) = fixture();
        let service = Arc::new(Service::new(Arc::new(visual_query::Control::default())));
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let released = Arc::new(AtomicBool::new(false));
        let done = released.clone();
        struct Slow {
            tx: std::sync::mpsc::SyncSender<()>,
            done: Arc<AtomicBool>,
        }
        impl Runner for Slow {
            fn usable(&mut self) -> bool {
                true
            }
            fn request(&mut self, _: &str, current: &dyn Fn() -> bool) -> Result<Value> {
                self.tx.send(()).unwrap();
                let start = Instant::now();
                while current() && start.elapsed() < Duration::from_secs(3) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                self.done.store(true, Ordering::SeqCst);
                Err(err("VISUAL_CANCELLED", "cancelled"))
            }
        }
        service
            .attach(
                &s.lock().unwrap(),
                Controller::new_budgeted(move |_, _, _| {
                    Ok(Box::new(Slow {
                        tx: tx.clone(),
                        done: done.clone(),
                    }))
                }),
            )
            .unwrap();
        let cloned = service.clone();
        let library = s.clone();
        let worker = std::thread::spawn(move || cloned.run(library, &request()));
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(s.try_lock().is_ok());
        assert!(service.admission.try_lock().is_ok());
        service.cancel();
        assert!(worker.join().unwrap().is_err());
        let until = Instant::now() + Duration::from_secs(1);
        while !released.load(Ordering::SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(released.load(Ordering::SeqCst));
    }
    #[test]
    fn session_error_propagates_without_fallback() {
        let (_t, s) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        service
            .attach(
                &s.lock().unwrap(),
                Controller::new_budgeted(|_, _, _| Err(err("VISUAL_START", "injected"))),
            )
            .unwrap();
        assert!(service
            .run(s, &request())
            .unwrap_err()
            .contains("VISUAL_START"));
    }
    #[test]
    fn routed_startup_timeout_preserves_budget_and_allows_fresh_retry() {
        let (_t, store) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        let deadlines = Arc::new(Mutex::new(Vec::new()));
        let observed = deadlines.clone();
        service
            .attach(
                &store.lock().unwrap(),
                Controller::new_budgeted(move |_, _, deadline| {
                    let mut seen = observed.lock().unwrap();
                    seen.push(deadline);
                    if seen.len() == 1 {
                        Err(err("VISUAL_TIMEOUT", "injected startup timeout"))
                    } else {
                        Ok(Box::new(Unit))
                    }
                }),
            )
            .unwrap();
        let first_start = Instant::now();
        let failure = service.run(store.clone(), &request()).unwrap_err();
        let first_end = Instant::now();
        assert!(failure.contains("VISUAL_TIMEOUT"));
        assert_eq!(service.status()["inflight"], 0);
        assert_eq!(service.status()["paused"], false);
        // A failed startup is not cached or converted into a successful fallback.
        let second_start = Instant::now();
        let recovered = service.run(store.clone(), &request()).unwrap();
        let second_end = Instant::now();
        assert_eq!(recovered["textEncodingReused"], false);
        assert!(recovered["fallbackReason"].is_null());
        let cached = service.run(store, &request()).unwrap();
        assert_eq!(cached["textEncodingReused"], true);
        let seen = deadlines.lock().unwrap();
        assert_eq!(seen.len(), 2);
        for (deadline, start, end) in [
            (seen[0], first_start, first_end),
            (seen[1], second_start, second_end),
        ] {
            assert!(deadline >= start + Duration::from_secs(90));
            assert!(deadline <= end + Duration::from_secs(90));
        }
        assert!(seen[1] > seen[0]);
    }
    fn blocking_service(s: &Arc<Mutex<Store>>) -> (Service, std::sync::mpsc::SyncSender<()>) {
        struct Block {
            rx: std::sync::mpsc::Receiver<()>,
        }
        impl Runner for Block {
            fn usable(&mut self) -> bool {
                true
            }
            fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
                Ok(vector())
            }
        }
        impl Drop for Block {
            fn drop(&mut self) {
                self.rx.recv_timeout(Duration::from_secs(5)).unwrap();
            }
        }
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let rx = Mutex::new(Some(rx));
        let service = Service::new(Arc::new(visual_query::Control::default()));
        service
            .attach(
                &s.lock().unwrap(),
                Controller::new_budgeted(move |_, _, _| {
                    Ok(Box::new(Block {
                        rx: rx.lock().unwrap().take().unwrap(),
                    }))
                }),
            )
            .unwrap();
        service.run(s.clone(), &request()).unwrap();
        (service, tx)
    }
    #[test]
    fn blocked_release_times_out_without_action_and_retries() {
        let (_t, s) = fixture();
        let (service, release) = blocking_service(&s);
        let called = std::cell::Cell::new(false);
        assert!(service
            .maintain(Duration::from_millis(30), || {
                called.set(true);
                Ok(())
            })
            .is_err());
        assert!(!called.get());
        assert_eq!(service.status()["paused"], true);
        assert!(service.status()["error"].is_string());
        assert!(service.run(s.clone(), &request()).is_err());
        release.send(()).unwrap();
        service
            .maintain(Duration::from_secs(1), || {
                assert!(s.try_lock().is_ok());
                Ok(())
            })
            .unwrap();
        assert_eq!(service.status()["paused"], false);
        assert!(service.status()["error"].is_null());
        assert!(service.admission.lock().unwrap().active.is_none());
        service.run(s, &request()).unwrap();
    }
    #[test]
    fn restore_failure_stays_paused_then_valid_backup_retries() {
        let (t, s) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        s.lock().unwrap().create_tag("saved").unwrap();
        let expected: i64 = s
            .lock()
            .unwrap()
            .conn
            .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))
            .unwrap();
        let archive = t.path().join("valid.sqtagbackup");
        s.lock().unwrap().export_backup(&archive).unwrap();
        s.lock().unwrap().create_tag("later").unwrap();
        let bad = t.path().join("bad.sqtagbackup");
        std::fs::write(&bad, b"bad").unwrap();
        assert!(service
            .maintain(Duration::from_secs(1), || s
                .lock()
                .unwrap()
                .restore_backup(&bad))
            .is_err());
        assert!(service.run(s.clone(), &request()).is_err());
        service
            .maintain(Duration::from_secs(1), || {
                let mut store = s.lock().unwrap();
                let value = store.restore_backup(&archive)?;
                store.validate()?;
                Ok(value)
            })
            .unwrap();
        assert_eq!(
            s.lock()
                .unwrap()
                .conn
                .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            expected
        );
        service.run(s, &request()).unwrap();
    }
    #[test]
    fn shutdown_timeout_keeps_stopped_and_retry_confirms_exit() {
        let (_t, s) = fixture();
        let (service, release) = blocking_service(&s);
        assert!(service.shutdown(Duration::from_millis(30)).is_err());
        assert!(!service.exit_ready());
        assert_eq!(service.status()["stopped"], true);
        assert!(service.run(s.clone(), &request()).is_err());
        release.send(()).unwrap();
        service.shutdown(Duration::from_secs(1)).unwrap();
        assert!(service.exit_ready());
        assert!(service.maintain(Duration::from_secs(1), || Ok(())).is_err());
    }
    #[test]
    fn maintenance_waits_for_native_asset_release_and_clears_old_pages() {
        struct Locked {
            _files: Vec<std::fs::File>,
        }
        impl Runner for Locked {
            fn usable(&mut self) -> bool {
                true
            }
            fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
                Ok(vector())
            }
        }
        let (t, s) = fixture();
        let probe = t.path().join("probe");
        std::fs::write(&probe, b"test").unwrap();
        let path = probe.clone();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        service
            .attach(
                &s.lock().unwrap(),
                Controller::new_budgeted(move |_, _, _| {
                    Ok(Box::new(Locked {
                        _files: crate::visual_runner_assets::hold_assets(
                            path.parent().unwrap(),
                            &["probe".to_owned()],
                        )?,
                    }))
                }),
            )
            .unwrap();
        let first = service.run(s.clone(), &request()).unwrap();
        assert!(std::fs::OpenOptions::new()
            .write(true)
            .open(&probe)
            .is_err());
        service
            .maintain(Duration::from_secs(1), || {
                drop(
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(&probe)
                        .unwrap(),
                );
                Ok(())
            })
            .unwrap();
        assert!(service
            .page(
                &s.lock().unwrap(),
                &json!({"sessionId":first["sessionId"],"request":request(),"offset":0,"limit":1})
            )
            .is_err());
    }
    #[test]
    fn invalid_install_keeps_paused_until_validated_disable() {
        let (t, s) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        let bad = t.path().join("bad.sqclippack");
        std::fs::write(&bad, b"bad").unwrap();
        let root = s.lock().unwrap().root.clone();
        assert!(service
            .maintain(
                Duration::from_secs(1),
                || crate::visual_capability::install(&root, &bad)
            )
            .is_err());
        assert_eq!(service.status()["paused"], true);
        assert!(service.run(s.clone(), &request()).is_err());
        // Simulated disable repair validates the temporary Store; no qualified model installation.
        service
            .maintain(Duration::from_secs(1), || s.lock().unwrap().validate())
            .unwrap();
        assert_eq!(service.status()["paused"], false);
    }
    #[test]
    fn enabling_missing_runner_fails_paused_without_factory() {
        let (_t, s) = fixture();
        let service = Service::new(Arc::new(visual_query::Control::default()));
        assert!(service.enable(&s).is_err());
        assert_eq!(service.status()["paused"], true);
        assert_eq!(service.status()["enabled"], false);
    }
    #[test]
    #[ignore = "Explicit installed runner enable and real query through application service"]
    fn real_runner_service_enable() {
        let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../")
            .canonicalize()
            .unwrap();
        let (_tmp, s) = fixture();
        let root = s.lock().unwrap().root.clone();
        let target = crate::visual_capability::location(&root);
        let source = repo.join("qa/visual-encoder/private-capability");
        let manifest: Value = serde_json::from_slice(crate::visual_host::MANIFEST).unwrap();
        for name in std::iter::once("encoder.manifest.json").chain(
            manifest["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v["path"].as_str().unwrap()),
        ) {
            let dest = target.join(name);
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::copy(source.join(name), dest).unwrap();
        }
        let service = Service::new(Arc::new(visual_query::Control::default()));
        crate::visual_runner_install::install(
            &root,
            &repo.join("qa/visual-retrieval/artifacts/text-lease-v1.sqrunnerpack"),
        )
        .unwrap();
        assert_eq!(service.status()["enabled"], false);
        service.enable(&s).unwrap();
        assert_eq!(service.status()["enabled"], true);
        let first = service.run(s.clone(), &request()).unwrap();
        assert!(first["fallbackReason"].is_null());
        assert_eq!(first["textEncodingReused"], false);
        assert_eq!(
            service.run(s.clone(), &request()).unwrap()["textEncodingReused"],
            true
        );
        let mut second = request();
        second["query"]["text"] = "夜晚建筑".into();
        assert!(service.run(s.clone(), &second).unwrap()["fallbackReason"].is_null());
        service
            .maintain(Duration::from_secs(10), || Ok(()))
            .unwrap();
        assert_eq!(service.status()["enabled"], false);
        drop(
            std::fs::OpenOptions::new()
                .write(true)
                .open(target.join("encoder.manifest.json"))
                .unwrap(),
        );
        let restarted = Service::new(Arc::new(visual_query::Control::default()));
        assert_eq!(restarted.status()["enabled"], false);
        service.shutdown(Duration::from_secs(5)).unwrap();
        std::fs::write(repo.join("qa/visual-retrieval/runner-enable-result.json"),json!({"installDoesNotEnable":true,"explicitEnable":true,"realQuery":true,"textCache":true,"differentDescriptionSucceeded":true,"disableReleases":true,"restartDefaultsOff":true,"syntheticImageVector":true}).to_string()).unwrap();
    }
}

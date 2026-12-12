use super::*;
use serde_json::json;
struct Fake {
    serial: u64,
    live: Arc<AtomicU64>,
}
impl Drop for Fake {
    fn drop(&mut self) {
        self.live.fetch_sub(1, Ordering::SeqCst);
    }
}
impl Runner for Fake {
    fn usable(&mut self) -> bool {
        true
    }
    fn request(&mut self, text: &str, current: &dyn Fn() -> bool) -> Result<Value> {
        if text == "slow" {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(2) {
                if !current() {
                    return Err(err("VISUAL_CANCELLED", "取消"));
                }
                thread::sleep(Duration::from_millis(2));
            }
        }
        Ok(json!({"serial":self.serial}))
    }
}
#[test]
fn reuse_invalidation_busy_late_result_and_shutdown() {
    let created = Arc::new(AtomicU64::new(0));
    let live = Arc::new(AtomicU64::new(0));
    let a = created.clone();
    let b = live.clone();
    let mut controller = Controller::new(move |serial, _| {
        a.fetch_add(1, Ordering::SeqCst);
        b.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake {
            serial,
            live: b.clone(),
        }))
    });
    let first = controller
        .submit("one")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert_eq!(
        controller
            .submit("two")
            .unwrap()
            .wait(Duration::from_secs(1))
            .unwrap(),
        first
    );
    assert_eq!(created.load(Ordering::SeqCst), 1);
    let old = controller.submit("fast").unwrap();
    while controller.state.busy.load(Ordering::SeqCst) {
        thread::sleep(Duration::from_millis(1));
    }
    controller.invalidate();
    assert!(old.wait(Duration::from_secs(1)).is_err());
    let next = controller
        .submit("new")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert_ne!(next, first);
    let pending = controller.submit("slow").unwrap();
    assert!(controller.submit("concurrent").is_err());
    controller.invalidate();
    assert!(pending.wait(Duration::from_secs(1)).is_err());
    controller.stop();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    assert!(controller.submit("closed").is_err());
}
#[test]
fn dropped_request_cancels_its_generation() {
    let live = Arc::new(AtomicU64::new(0));
    let b = live.clone();
    let mut c = Controller::new(move |serial, _| {
        b.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake {
            serial,
            live: b.clone(),
        }))
    });
    let p = c.submit("slow").unwrap();
    drop(p);
    c.stop();
    assert_eq!(live.load(Ordering::SeqCst), 0);
}
#[test]
fn visual_query_pipeline_uses_owner_without_store_lock() {
    struct VectorRunner;
    impl Runner for VectorRunner {
        fn usable(&mut self) -> bool {
            true
        }
        fn request(&mut self, _: &str, current: &dyn Fn() -> bool) -> Result<Value> {
            if !current() {
                return Err(err("VISUAL_CANCELLED", "取消"));
            }
            let mut a = vec![0.; 512];
            a[0] = 1.;
            Ok(json!({"spaceId":crate::visual_host::SPACE,"vector":a}))
        }
    }
    let d = crate::fsops::TmpDir::new();
    let mut store = crate::db::Store::open(&d.path().join("library")).unwrap();
    let image = d.path().join("source.png");
    image::RgbImage::new(8, 8).save(&image).unwrap();
    store
        .add_file(&crate::fsops::inspect(&image).unwrap())
        .unwrap();
    let id: String = store
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    let mut vector = vec![0.; 512];
    vector[0] = 1.;
    let output = json!({"spaceId":crate::visual_host::SPACE,"vector":vector});
    let prepared = crate::visual_index::prepare(&store, &id).unwrap();
    crate::visual_index::commit(&store, &prepared, &output, 1, || true).unwrap();
    let cap = crate::visual_capability::location(&store.root);
    std::fs::create_dir_all(&cap).unwrap();
    std::fs::write(cap.join("encoder.manifest.json"), b"test presence").unwrap();
    let shared = Arc::new(Mutex::new(store));
    let calls = Arc::new(AtomicU64::new(0));
    let n = calls.clone();
    let mut manager = Controller::new(move |_, _| {
        n.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(VectorRunner))
    });
    let control = crate::visual_query::Control::default();
    for (i, text) in ["scene-a", "scene-b", "scene-b", "scene-c"]
        .iter()
        .enumerate()
    {
        if i == 3 {
            manager.invalidate();
            control.cancel();
        }
        let request = json!({"query":{"text":text},"retrieval":"local","ranking":"rrf"});
        let value =
            crate::visual_query::run_with(shared.clone(), &control, &request, |_, text, _| {
                assert!(shared.try_lock().is_ok());
                manager.submit(text)?.wait(Duration::from_secs(2))
            })
            .unwrap();
        assert_eq!(value["visualCandidates"], 1);
        assert_eq!(value["files"][0]["id"], id);
        if i == 2 {
            assert_eq!(value["textEncodingReused"], true);
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    manager.stop();
}
#[test]
fn pause_releases_active_session_and_resumes_new_generation() {
    let live = Arc::new(AtomicU64::new(0));
    let b = live.clone();
    let mut c = Controller::new(move |serial, _| {
        b.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake {
            serial,
            live: b.clone(),
        }))
    });
    let first = c
        .submit("first")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    let pending = c.submit("slow").unwrap();
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    assert!(c.submit("paused").is_err());
    assert!(pending.wait(Duration::from_secs(1)).is_err());
    c.resume().unwrap();
    let next = c
        .submit("next")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert_ne!(first, next);
    // Exercise admission immediately after repeated owner acknowledgements.
    for _ in 0..32 {
        c.pause_and_wait(Duration::from_secs(1)).unwrap();
        c.resume().unwrap();
        c.submit("resumed")
            .unwrap()
            .wait(Duration::from_secs(1))
            .unwrap();
    }

    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    c.stop();
    assert!(c.resume().is_err());
    assert!(c.pause_and_wait(Duration::from_secs(1)).is_err());
}
#[test]
fn pause_timeout_does_not_acknowledge_blocked_destructor() {
    struct SlowDrop {
        release: mpsc::Receiver<()>,
        entered: mpsc::SyncSender<()>,
    }
    impl Runner for SlowDrop {
        fn usable(&mut self) -> bool {
            true
        }
        fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
            Ok(json!({}))
        }
    }
    impl Drop for SlowDrop {
        fn drop(&mut self) {
            self.entered.send(()).unwrap();
            self.release.recv_timeout(Duration::from_secs(5)).unwrap();
        }
    }
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let (entered_tx, entered_rx) = mpsc::sync_channel(1);
    let release = Mutex::new(Some(release_rx));
    let mut c = Controller::new(move |_, _| {
        Ok(Box::new(SlowDrop {
            release: release.lock().unwrap().take().unwrap(),
            entered: entered_tx.clone(),
        }))
    });
    c.submit("ready")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert!(c.pause_and_wait(Duration::from_millis(50)).is_err());
    let called = std::cell::Cell::new(false);
    assert!(c
        .maintain(
            Duration::from_millis(10),
            || {
                called.set(true);
                Ok(())
            },
            || Ok(())
        )
        .is_err());
    assert!(!called.get());
    entered_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(c.submit("paused").is_err());
    assert!(c.resume().is_err());
    release_tx.send(()).unwrap();
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    assert!(c.resume().is_err());
    c.maintain(Duration::from_secs(1), || Ok(()), || Ok(()))
        .unwrap();
    c.stop();
}
#[test]
fn pause_during_factory_waits_for_factory_assets() {
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let release = Mutex::new(release_rx);
    let live = Arc::new(AtomicU64::new(0));
    let b = live.clone();
    let mut c = Controller::new(move |serial, _| {
        b.fetch_add(1, Ordering::SeqCst);
        let runner = Fake {
            serial,
            live: b.clone(),
        };
        started_tx.send(()).unwrap();
        release
            .lock()
            .unwrap()
            .recv_timeout(Duration::from_secs(5))
            .unwrap();
        Ok(Box::new(runner))
    });
    let pending = c.submit("starting").unwrap();
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(c.pause_and_wait(Duration::from_millis(20)).is_err());
    assert_eq!(live.load(Ordering::SeqCst), 1);
    assert!(c.resume().is_err());
    drop(pending);
    release_tx.send(()).unwrap();
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    c.resume().unwrap();
    c.stop();
}
struct SnapshotRunner {
    serial: u64,
    snapshot: Value,
    _assets: Vec<std::fs::File>,
}
impl Runner for SnapshotRunner {
    fn usable(&mut self) -> bool {
        true
    }
    fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
        Ok(json!({"serial":self.serial,"snapshot":self.snapshot}))
    }
}
#[test]
fn maintenance_restores_real_isolated_backup_after_rejected_archive() {
    let tmp = crate::fsops::TmpDir::new();
    let root = tmp.path().join("library");
    let store = std::cell::RefCell::new(crate::db::Store::open(&root).unwrap());
    store.borrow_mut().create_tag("备份标签").unwrap();
    let archive = tmp.path().join("valid.sqtagbackup");
    store.borrow().export_backup(&archive).unwrap();
    store.borrow_mut().create_tag("后来标签").unwrap();
    let invalid = tmp.path().join("invalid.sqtagbackup");
    std::fs::write(&invalid, b"invalid archive").unwrap();
    let db_path = store.borrow().conn.path().unwrap().to_owned();
    let mut c = Controller::new(move |serial, _| {
        let conn = rusqlite::Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get(0))
            .unwrap();
        Ok(Box::new(SnapshotRunner {
            serial,
            snapshot: json!(count),
            _assets: vec![],
        }))
    });
    let first = c
        .submit("before")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert_eq!(first["snapshot"], 2);
    let old = c.submit("unconsumed").unwrap();
    assert!(c
        .maintain(
            Duration::from_secs(2),
            || store.borrow_mut().restore_backup(&invalid),
            || store.borrow().validate()
        )
        .is_err());
    assert!(old.wait(Duration::from_secs(1)).is_err());
    assert!(c.submit("paused").is_err());
    assert!(c.resume().is_err());
    assert_eq!(
        store
            .borrow()
            .conn
            .query_row("SELECT COUNT(*) FROM tags", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
    c.maintain(
        Duration::from_secs(2),
        || store.borrow_mut().restore_backup(&archive),
        || store.borrow().validate(),
    )
    .unwrap();
    let next = c
        .submit("after")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert_eq!(next["snapshot"], 1);
    assert_ne!(first["serial"], next["serial"]);
    c.stop();
}
#[test]
fn maintenance_rejected_install_then_replaces_isolated_asset() {
    let tmp = crate::fsops::TmpDir::new();
    let asset = tmp.path().join("asset.lock");
    std::fs::write(&asset, b"old").unwrap();
    let path = asset.clone();
    let mut c = Controller::new(move |serial, _| {
        let handles = crate::visual_runner_experiment::hold_assets(
            path.parent().unwrap(),
            &["asset.lock".to_owned()],
        )?;
        Ok(Box::new(SnapshotRunner {
            serial,
            snapshot: json!(std::fs::read_to_string(&path).unwrap()),
            _assets: handles,
        }))
    });
    let first = c
        .submit("before")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert!(std::fs::write(&asset, b"blocked").is_err());
    let bad = tmp.path().join("invalid.sqclippack");
    std::fs::write(&bad, b"invalid archive").unwrap();
    let target = tmp.path().join("installation");
    assert!(c
        .maintain(
            Duration::from_secs(1),
            || crate::visual_capability::install(&target, &bad),
            || Ok(())
        )
        .is_err());
    assert!(!crate::visual_capability::location(&target).exists());
    assert!(c.resume().is_err());
    c.maintain(
        Duration::from_secs(1),
        || std::fs::write(&asset, b"new").map_err(|e| err("TEST_IO", e)),
        || {
            if std::fs::read(&asset).unwrap() != b"new" {
                return Err(err("TEST_INVALID", "asset mismatch"));
            }
            Ok(())
        },
    )
    .unwrap();
    let next = c
        .submit("after")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    assert_eq!(next["snapshot"], "new");
    assert_ne!(first["serial"], next["serial"]);
    assert!(std::fs::write(&asset, b"blocked").is_err());
    c.stop();
}
#[test]
fn maintenance_validation_failure_requires_repair_before_resume() {
    let live = Arc::new(AtomicU64::new(0));
    let b = live.clone();
    let mut c = Controller::new(move |serial, _| {
        b.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake {
            serial,
            live: b.clone(),
        }))
    });
    let revision = std::cell::Cell::new(0);
    assert!(c
        .maintain(
            Duration::from_secs(1),
            || {
                revision.set(1);
                Ok(())
            },
            || Err(err("TEST_INVALID", "postcondition"))
        )
        .is_err());
    assert_eq!(revision.get(), 1); // No implicit rollback promise.
    assert!(c.resume().is_err());
    assert!(c.submit("unsafe").is_err());
    c.maintain(
        Duration::from_secs(1),
        || {
            revision.set(2);
            Ok(())
        },
        || {
            assert_eq!(revision.get(), 2);
            Ok(())
        },
    )
    .unwrap();
    c.submit("repaired")
        .unwrap()
        .wait(Duration::from_secs(1))
        .unwrap();
    c.stop();
}
#[test]
fn maintenance_unwind_keeps_admission_closed() {
    let mut c = Controller::new(|_, _| Err(err("TEST_UNUSED", "no session required")));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = c.maintain(
            Duration::from_secs(1),
            || -> Result<()> { panic!("injected maintenance panic") },
            || Ok(()),
        );
    }));
    assert!(result.is_err());
    assert!(c.resume().is_err());
    assert!(c.submit("unsafe").is_err());
    c.maintain(Duration::from_secs(1), || Ok(()), || Ok(()))
        .unwrap();
    c.stop();
}
#[test]
#[ignore = "Explicit Rust actor query-controller model reuse and invalidation"]
fn real_owner_reuses_and_restarts() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let root = std::path::PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
    let cap = root.join("qa/visual-encoder/private-capability");
    let bundle = root.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a");
    let (mut controller, created) = real_controller(cap, bundle, None);
    let a = controller
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    let b = controller
        .submit("夜晚亮灯的建筑")
        .unwrap()
        .wait(Duration::from_secs(10))
        .unwrap();
    assert_eq!(a["generation"], b["generation"]);
    assert_eq!(created.load(Ordering::SeqCst), 1);
    controller.invalidate();
    let c = controller
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    assert_ne!(a["generation"], c["generation"]);
    assert_eq!(a["vector"], c["vector"]);
    controller.stop();
    std::fs::write(root.join("qa/visual-retrieval/rust-control-result.json"),json!({"reusedSameProcess":true,"restartAfterInvalidation":true,"vectorUnchangedAfterRestart":true,"createdSessions":created.load(Ordering::SeqCst),"productionQueryChanged":false}).to_string()).unwrap();
}

fn real_controller(
    cap: std::path::PathBuf,
    bundle: std::path::PathBuf,
    marker: Option<std::path::PathBuf>,
) -> (Controller, Arc<AtomicU64>) {
    use crate::{visual_host, visual_runner_experiment as e};
    let created = Arc::new(AtomicU64::new(0));
    let stats = created.clone();
    let controller = Controller::new(move |serial, current| {
        let m: Value = serde_json::from_slice(visual_host::MANIFEST).unwrap();
        let mut names = vec!["encoder.manifest.json".to_owned()];
        names.extend(
            m["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["path"].as_str().unwrap().to_owned()),
        );
        let mut handles = e::hold_assets(&cap, &names)?;
        if let Some(marker) = &marker {
            handles.extend(e::hold_assets(
                marker.parent().unwrap(),
                &["asset.lock".to_owned()],
            )?);
        }
        let d: Value =
            serde_json::from_slice(&std::fs::read(bundle.join("manifest.draft.json")).unwrap())
                .unwrap();
        let mut names = vec!["manifest.draft.json".to_owned()];
        names.extend(
            d["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| format!("runner/{}", f["path"].as_str().unwrap())),
        );
        handles.extend(e::hold_assets(&bundle, &names)?);
        visual_host::verify(&cap, &|| current())?;
        e::verify_runner(&bundle)?;
        let session = Session::launch_current(
            &cap,
            &bundle.join("runner/entry.py"),
            &[cap.as_os_str(), std::ffi::OsStr::new(e::EXECUTION)],
            serial as i64,
            handles,
            Duration::from_secs(30),
            Duration::from_secs(60),
            &|| current(),
        )?;
        stats.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(session))
    });
    (controller, created)
}

#[test]
#[ignore = "Explicit real model pause barrier and native asset handle release"]
fn real_pause_barrier_releases_assets() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let root = std::path::PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
    let tmp = crate::fsops::TmpDir::new();
    let marker = tmp.path().join("asset.lock");
    std::fs::write(&marker, b"isolated asset probe").unwrap();
    let (mut c, created) = real_controller(
        root.join("qa/visual-encoder/private-capability"),
        root.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a"),
        Some(marker.clone()),
    );
    let first = c
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    let open_write = || std::fs::OpenOptions::new().write(true).open(&marker);
    assert!(
        open_write().is_err(),
        "active native handle must prevent write access"
    );
    c.pause_and_wait(Duration::from_secs(10)).unwrap();
    assert!(c.submit("paused").is_err());
    drop(open_write().expect("acknowledged barrier must release native asset handle"));
    c.resume().unwrap();
    let next = c
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    assert_ne!(first["generation"], next["generation"]);
    assert_eq!(first["vector"], next["vector"]);
    assert!(open_write().is_err());
    c.pause_and_wait(Duration::from_secs(10)).unwrap();
    drop(open_write().unwrap());
    c.stop();
    std::fs::write(
        root.join("qa/visual-retrieval/rust-barrier-result.json"),
        json!({
            "nativeWriteDeniedWhileActive":true,"nativeWriteAllowedAfterBarrier":true,
            "pausedAdmissionRejected":true,"newGenerationAfterResume":true,
            "vectorUnchanged":true,"createdSessions":created.load(Ordering::SeqCst),
            "productionHooksConnected":false
        })
        .to_string(),
    )
    .unwrap();
}

#[test]
#[ignore = "Explicit real model maintenance failure, repair and new generation"]
fn real_maintenance_failure_and_repair() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let root = std::path::PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
    let tmp = crate::fsops::TmpDir::new();
    let marker = tmp.path().join("asset.lock");
    std::fs::write(&marker, b"before").unwrap();
    let (mut c, created) = real_controller(
        root.join("qa/visual-encoder/private-capability"),
        root.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a"),
        Some(marker.clone()),
    );
    let first = c
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    assert!(std::fs::write(&marker, b"blocked").is_err());
    let result = c.maintain(
        Duration::from_secs(10),
        || std::fs::write(&marker, b"incomplete").map_err(|e| err("TEST_IO", e)),
        || Err(err("TEST_INVALID", "injected postcondition failure")),
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&marker).unwrap(), b"incomplete");
    assert!(c.submit("paused").is_err());
    assert!(c.resume().is_err());
    c.maintain(
        Duration::from_secs(10),
        || std::fs::write(&marker, b"repaired").map_err(|e| err("TEST_IO", e)),
        || {
            if std::fs::read(&marker).unwrap() == b"repaired" {
                Ok(())
            } else {
                Err(err("TEST_INVALID", "not repaired"))
            }
        },
    )
    .unwrap();
    let next = c
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    assert_ne!(first["generation"], next["generation"]);
    assert_eq!(first["vector"], next["vector"]);
    assert!(std::fs::write(&marker, b"blocked").is_err());
    c.stop();
    std::fs::write(
        root.join("qa/visual-retrieval/rust-maintenance-result.json"),
        json!({
            "maintenanceWriteAfterRelease":true,"postconditionFailurePaused":true,
            "directResumeRejected":true,"repairRetrySucceeded":true,
            "newGeneration":true,"vectorUnchanged":true,
            "createdSessions":created.load(Ordering::SeqCst),"productionHooksConnected":false,
            "assetReplacementScope":"isolated temporary marker; approved model and runner untouched"
        })
        .to_string(),
    )
    .unwrap();
}

fn pipeline_fixture() -> (crate::fsops::TmpDir, Arc<Mutex<crate::db::Store>>, String) {
    let tmp = crate::fsops::TmpDir::new();
    let mut store = crate::db::Store::open(&tmp.path().join("library")).unwrap();
    let image = tmp.path().join("source.png");
    image::RgbImage::new(8, 8).save(&image).unwrap();
    store
        .add_file(&crate::fsops::inspect(&image).unwrap())
        .unwrap();
    let id: String = store
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    commit_unit_vector(&store, &id);
    let cap = crate::visual_capability::location(&store.root);
    std::fs::create_dir_all(&cap).unwrap();
    std::fs::write(cap.join("encoder.manifest.json"), b"test presence only").unwrap();
    (tmp, Arc::new(Mutex::new(store)), id)
}
fn unit_vector() -> Value {
    let mut vector = vec![0.; 512];
    vector[0] = 1.;
    json!({"spaceId":crate::visual_host::SPACE,"vector":vector})
}
fn commit_unit_vector(s: &crate::db::Store, id: &str) {
    let prepared = crate::visual_index::prepare(s, id).unwrap();
    crate::visual_index::commit(s, &prepared, &unit_vector(), 1, || true).unwrap();
}
fn pipeline_request() -> Value {
    json!({"query":{"text":"建筑","limit":1},"retrieval":"local","ranking":"rrf"})
}
fn pipeline_page(value: &Value, request: &Value) -> Value {
    json!({"sessionId":value["sessionId"],"request":request,"offset":0,"limit":1})
}
fn vector_controller(calls: Arc<AtomicU64>) -> Controller {
    struct UnitRunner;
    impl Runner for UnitRunner {
        fn usable(&mut self) -> bool {
            true
        }
        fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
            Ok(unit_vector())
        }
    }
    Controller::new(move |_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(UnitRunner))
    })
}
fn pipeline_run(
    shared: Arc<Mutex<crate::db::Store>>,
    query: &crate::visual_query::Control,
    c: &Controller,
) -> Result<Value> {
    crate::visual_query::run_with(shared, query, &pipeline_request(), |_, text, _| {
        c.submit(text)?.wait(Duration::from_secs(2))
    })
}
#[test]
fn query_maintenance_restores_backup_and_rejects_old_pages() {
    let (tmp, shared, first_id) = pipeline_fixture();
    let archive = tmp.path().join("before.sqtagbackup");
    shared.lock().unwrap().export_backup(&archive).unwrap();
    let image = tmp.path().join("second.png");
    image::RgbImage::new(9, 9).save(&image).unwrap();
    let second_id = {
        let mut s = shared.lock().unwrap();
        s.add_file(&crate::fsops::inspect(&image).unwrap()).unwrap();
        let id: String = s
            .conn
            .query_row("SELECT id FROM files WHERE id<>?", [&first_id], |r| {
                r.get(0)
            })
            .unwrap();
        commit_unit_vector(&s, &id);
        id
    };
    let calls = Arc::new(AtomicU64::new(0));
    let mut c = vector_controller(calls.clone());
    let query = crate::visual_query::Control::default();
    let before = pipeline_run(shared.clone(), &query, &c).unwrap();
    assert_eq!(before["total"], 2);
    let cached = pipeline_run(shared.clone(), &query, &c).unwrap();
    assert_eq!(cached["textEncodingReused"], true);
    c.maintain_query(
        &query,
        Duration::from_secs(2),
        || {
            let mut s = shared.lock().unwrap();
            s.restore_backup(&archive)?;
            // Restore deliberately clears derived vectors. Reindex the restored fixture.
            commit_unit_vector(&s, &first_id);
            Ok(())
        },
        || shared.lock().unwrap().validate(),
    )
    .unwrap();
    assert!(crate::visual_query::page(
        &shared.lock().unwrap(),
        &query,
        &pipeline_page(&before, &pipeline_request())
    )
    .is_err());
    let after = pipeline_run(shared.clone(), &query, &c).unwrap();
    assert_eq!(after["textEncodingReused"], false);
    assert_eq!(after["total"], 1);
    assert_eq!(after["files"][0]["id"], first_id);
    assert!(shared.lock().unwrap().file(&second_id).is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    c.stop();
}
#[test]
fn query_maintenance_failure_blocks_cached_queries_and_pages() {
    let (_tmp, shared, _) = pipeline_fixture();
    let calls = Arc::new(AtomicU64::new(0));
    let mut c = vector_controller(calls.clone());
    let query = crate::visual_query::Control::default();
    let before = pipeline_run(shared.clone(), &query, &c).unwrap();
    assert!(c
        .maintain_query(
            &query,
            Duration::from_secs(1),
            || Err::<(), _>(err("TEST_FAIL", "maintenance")),
            || Ok(())
        )
        .is_err());
    assert!(pipeline_run(shared.clone(), &query, &c)
        .unwrap_err()
        .contains("VISUAL_PAUSED"));
    assert!(crate::visual_query::page(
        &shared.lock().unwrap(),
        &query,
        &pipeline_page(&before, &pipeline_request())
    )
    .is_err());
    assert!(c.resume().is_err());
    assert!(c
        .maintain_query(
            &query,
            Duration::from_secs(1),
            || Ok(()),
            || Err(err("TEST_INVALID", "postcondition"))
        )
        .is_err());
    assert!(pipeline_run(shared.clone(), &query, &c).is_err());
    c.maintain_query(&query, Duration::from_secs(1), || Ok(()), || Ok(()))
        .unwrap();
    // Data is unchanged: this rejects because maintenance cleared the session.
    assert!(crate::visual_query::page(
        &shared.lock().unwrap(),
        &query,
        &pipeline_page(&before, &pipeline_request())
    )
    .is_err());
    let after = pipeline_run(shared.clone(), &query, &c).unwrap();
    assert_eq!(after["textEncodingReused"], false);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    c.stop();
}
#[test]
fn query_maintenance_drains_cancelled_encoding_before_action() {
    let (_tmp, shared, _) = pipeline_fixture();
    let query = Arc::new(crate::visual_query::Control::default());
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let q = query.clone();
    let s = shared.clone();
    let finished = Arc::new(AtomicBool::new(false));
    let done = finished.clone();
    let join = thread::spawn(move || {
        let value = crate::visual_query::run_with(s, &q, &pipeline_request(), |_, _, current| {
            started_tx.send(()).unwrap();
            let start = Instant::now();
            while current() && start.elapsed() < Duration::from_secs(3) {
                thread::sleep(Duration::from_millis(1));
            }
            assert!(!current());
            Ok(unit_vector())
        });
        done.store(true, Ordering::SeqCst);
        value
    });
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let mut c = vector_controller(Arc::new(AtomicU64::new(0)));
    c.maintain_query(
        &query,
        Duration::from_secs(2),
        || {
            // Query busy is cleared on return; the caller thread may not have set its flag yet.
            assert!(shared.try_lock().is_ok());
            Ok(())
        },
        || Ok(()),
    )
    .unwrap();
    assert!(join
        .join()
        .unwrap()
        .unwrap_err()
        .contains("VISUAL_CANCELLED"));
    assert!(finished.load(Ordering::SeqCst));
    let after = pipeline_run(shared, &query, &c).unwrap();
    assert_eq!(after["textEncodingReused"], false);
    c.stop();
}
#[test]
fn query_maintenance_timeout_does_not_run_action_or_reopen() {
    let (_tmp, shared, _) = pipeline_fixture();
    let query = Arc::new(crate::visual_query::Control::default());
    let q = query.clone();
    let s = shared.clone();
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let join = thread::spawn(move || {
        crate::visual_query::run_with(s, &q, &pipeline_request(), |_, _, _| {
            started_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
            Ok(unit_vector())
        })
    });
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    let mut c = vector_controller(Arc::new(AtomicU64::new(0)));
    let called = std::cell::Cell::new(false);
    assert!(c
        .maintain_query(
            &query,
            Duration::from_millis(30),
            || {
                called.set(true);
                Ok(())
            },
            || Ok(())
        )
        .is_err());
    assert!(!called.get());
    assert!(pipeline_run(shared.clone(), &query, &c).is_err());
    release_tx.send(()).unwrap();
    assert!(join.join().unwrap().is_err());
    assert!(c.resume().is_err());
    c.maintain_query(&query, Duration::from_secs(1), || Ok(()), || Ok(()))
        .unwrap();
    assert_eq!(
        pipeline_run(shared, &query, &c).unwrap()["textEncodingReused"],
        false
    );
    c.stop();
}

// Binding is an identity check for an experimental factory, not execution approval.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Binding {
    root: std::path::PathBuf,
    library_id: String,
    base: std::path::PathBuf,
    runner: std::path::PathBuf,
    execution: String,
    space: String,
}
impl Binding {
    fn capture(
        store: &crate::db::Store,
        execution: &str,
        space: &str,
        runner: &std::path::Path,
    ) -> Result<Self> {
        if execution != crate::visual_runner_experiment::EXECUTION
            || space != crate::visual_host::SPACE
        {
            return Err(err("VISUAL_CONTEXT", "未知实验执行身份或向量空间"));
        }
        let root = store
            .root
            .canonicalize()
            .map_err(|e| err("VISUAL_CONTEXT", e))?;
        let library_id: String = store
            .conn
            .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                r.get(0)
            })
            .map_err(sql_err)?;
        uuid::Uuid::parse_str(&library_id).map_err(|e| err("VISUAL_CONTEXT", e))?;
        let base = crate::visual_capability::location(&root)
            .canonicalize()
            .map_err(|e| err("VISUAL_CONTEXT", e))?;
        let runner = runner
            .canonicalize()
            .map_err(|e| err("VISUAL_CONTEXT", e))?;
        if !base.is_dir() || !runner.is_dir() {
            return Err(err("VISUAL_CONTEXT", "执行资产目录无效"));
        }
        Ok(Self {
            root,
            library_id,
            base,
            runner,
            execution: execution.into(),
            space: space.into(),
        })
    }
    fn matches_store(&self, store: &crate::db::Store) -> Result<()> {
        let now = Self::capture(store, &self.execution, &self.space, &self.runner)?;
        if now != *self {
            return Err(err("VISUAL_CONTEXT", "查询资料库与执行上下文不符"));
        }
        Ok(())
    }
}
type BoundFactory =
    Arc<dyn Fn(&Binding, u64, &dyn Fn() -> bool, Instant) -> Result<Box<dyn Runner>> + Send + Sync>;
struct BoundQueries {
    query: Arc<crate::visual_query::Control>,
    controller: Option<Controller>,
    binding: Option<Binding>,
    factory: BoundFactory,
}
impl BoundQueries {
    fn new(factory: BoundFactory) -> Self {
        let query = Arc::new(crate::visual_query::Control::default());
        query.require_encoding_errors();
        query.begin_maintenance();
        Self {
            query,
            controller: None,
            binding: None,
            factory,
        }
    }
    fn switch(
        &mut self,
        shared: &Arc<Mutex<crate::db::Store>>,
        execution: &str,
        space: &str,
        runner: &std::path::Path,
        timeout: Duration,
    ) -> Result<()> {
        self.query.begin_maintenance();
        if let Some(c) = self.controller.as_mut() {
            c.pause_and_wait(timeout)?;
        }
        self.query.drain_and_clear(timeout)?;
        // Retire the old factory before validating/accepting a replacement.
        if let Some(mut c) = self.controller.take() {
            c.stop();
        }
        self.binding = None;
        let binding = {
            let store = shared
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
            Binding::capture(&store, execution, space, runner)?
        };
        let context = binding.clone();
        let factory = self.factory.clone();
        let controller = Controller::new_budgeted(move |serial, current, deadline| {
            factory(&context, serial, current, deadline)
        });
        self.binding = Some(binding);
        self.controller = Some(controller);
        self.query.end_maintenance();
        Ok(())
    }
    fn check(&self, shared: &Arc<Mutex<crate::db::Store>>) -> Result<()> {
        let binding = self
            .binding
            .as_ref()
            .ok_or_else(|| err("VISUAL_CONTEXT", "尚无有效执行上下文"))?;
        let store = shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
        binding.matches_store(&store)
    }
    fn run(&self, shared: Arc<Mutex<crate::db::Store>>, request: &Value) -> Result<Value> {
        self.run_until(shared, request, Instant::now() + Duration::from_secs(90))
    }
    fn run_until(
        &self,
        shared: Arc<Mutex<crate::db::Store>>,
        request: &Value,
        deadline: Instant,
    ) -> Result<Value> {
        if Instant::now() >= deadline {
            return Err(err("VISUAL_TIMEOUT", "查询预算已耗尽"));
        }
        // Validate before run_with can return a cached vector or local fallback.
        self.check(&shared)?;
        let controller = self
            .controller
            .as_ref()
            .ok_or_else(|| err("VISUAL_CONTEXT", "缺少控制器"))?;
        let value =
            crate::visual_query::run_with(shared, &self.query, request, |_, text, current| {
                controller
                    .submit_until(text, deadline)?
                    .wait_current(deadline.saturating_duration_since(Instant::now()), current)
            })?;
        if Instant::now() >= deadline {
            self.query.cancel();
            return Err(err("VISUAL_TIMEOUT", "查询预算已耗尽"));
        }
        Ok(value)
    }
    fn page(&self, shared: &Arc<Mutex<crate::db::Store>>, request: &Value) -> Result<Value> {
        self.check(shared)?;
        crate::visual_query::page(
            &*shared
                .lock()
                .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?,
            &self.query,
            request,
        )
    }
}
fn binding_factory(events: Arc<Mutex<Vec<Binding>>>, live: Arc<AtomicU64>) -> BoundFactory {
    struct BoundRunner {
        live: Arc<AtomicU64>,
    }
    impl Runner for BoundRunner {
        fn usable(&mut self) -> bool {
            true
        }
        fn request(&mut self, _: &str, _: &dyn Fn() -> bool) -> Result<Value> {
            Ok(unit_vector())
        }
    }
    impl Drop for BoundRunner {
        fn drop(&mut self) {
            self.live.fetch_sub(1, Ordering::SeqCst);
        }
    }
    Arc::new(move |binding, _, _, _| {
        assert_eq!(
            live.load(Ordering::SeqCst),
            0,
            "old session must retire before new factory"
        );
        events.lock().unwrap().push(binding.clone());
        live.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(BoundRunner { live: live.clone() }))
    })
}
fn bind(
    m: &mut BoundQueries,
    s: &Arc<Mutex<crate::db::Store>>,
    runner: &std::path::Path,
) -> Result<()> {
    m.switch(
        s,
        crate::visual_runner_experiment::EXECUTION,
        crate::visual_host::SPACE,
        runner,
        Duration::from_secs(2),
    )
}
#[test]
fn bound_queries_reuse_same_context_and_reject_other_library_before_cache() {
    let (tmp, a, a_id) = pipeline_fixture();
    let (_btmp, b, _) = pipeline_fixture();
    let events = Arc::new(Mutex::new(vec![]));
    let live = Arc::new(AtomicU64::new(0));
    let mut m = BoundQueries::new(binding_factory(events.clone(), live));
    assert!(m.run(a.clone(), &pipeline_request()).is_err());
    bind(&mut m, &a, tmp.path()).unwrap();
    let first = m.run(a.clone(), &pipeline_request()).unwrap();
    assert_eq!(first["files"][0]["id"], a_id);
    assert_eq!(
        m.run(a.clone(), &pipeline_request()).unwrap()["textEncodingReused"],
        true
    );
    assert!(m
        .run(b.clone(), &pipeline_request())
        .unwrap_err()
        .contains("VISUAL_CONTEXT"));
    assert!(m
        .page(&b, &pipeline_page(&first, &pipeline_request()))
        .is_err());
    assert_eq!(events.lock().unwrap().len(), 1);
}
#[test]
fn bound_queries_switch_library_retires_factory_and_old_pages() {
    let (ta, a, a_id) = pipeline_fixture();
    let (tb, b, b_id) = pipeline_fixture();
    let events = Arc::new(Mutex::new(vec![]));
    let live = Arc::new(AtomicU64::new(0));
    let mut m = BoundQueries::new(binding_factory(events.clone(), live.clone()));
    bind(&mut m, &a, ta.path()).unwrap();
    let first = m.run(a.clone(), &pipeline_request()).unwrap();
    bind(&mut m, &b, tb.path()).unwrap();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    assert!(m.run(a.clone(), &pipeline_request()).is_err());
    assert!(m
        .page(&b, &pipeline_page(&first, &pipeline_request()))
        .is_err());
    let next = m.run(b.clone(), &pipeline_request()).unwrap();
    assert_eq!(next["textEncodingReused"], false);
    assert_eq!(next["files"][0]["id"], b_id);
    assert_ne!(a_id, b_id);
    let e = events.lock().unwrap();
    assert_eq!(e.len(), 2);
    assert_ne!(e[0].root, e[1].root);
    assert_ne!(e[0].library_id, e[1].library_id);
    assert_eq!(e[1], *m.binding.as_ref().unwrap());
}
#[test]
fn bound_queries_same_path_new_library_identity_requires_rebind() {
    let (tmp, s, _) = pipeline_fixture();
    let events = Arc::new(Mutex::new(vec![]));
    let mut m = BoundQueries::new(binding_factory(events.clone(), Arc::new(AtomicU64::new(0))));
    bind(&mut m, &s, tmp.path()).unwrap();
    let first = m.run(s.clone(), &pipeline_request()).unwrap();
    s.lock()
        .unwrap()
        .conn
        .execute(
            "UPDATE library_meta SET value=? WHERE key='id'",
            [uuid::Uuid::new_v4().to_string()],
        )
        .unwrap();
    assert!(m.run(s.clone(), &pipeline_request()).is_err());
    assert!(m
        .page(&s, &pipeline_page(&first, &pipeline_request()))
        .is_err());
    bind(&mut m, &s, tmp.path()).unwrap();
    assert_eq!(
        m.run(s.clone(), &pipeline_request()).unwrap()["textEncodingReused"],
        false
    );
    let e = events.lock().unwrap();
    assert_eq!(e[0].root, e[1].root);
    assert_ne!(e[0].library_id, e[1].library_id);
}
#[test]
fn bound_queries_runner_relocation_rebinds_and_normalizes_paths() {
    let (tmp, s, _) = pipeline_fixture();
    let a = tmp.path().join("runner-a");
    let b = tmp.path().join("迁移候选");
    std::fs::create_dir(&a).unwrap();
    std::fs::create_dir(&b).unwrap();
    let events = Arc::new(Mutex::new(vec![]));
    let mut m = BoundQueries::new(binding_factory(events.clone(), Arc::new(AtomicU64::new(0))));
    bind(&mut m, &s, &a).unwrap();
    m.run(s.clone(), &pipeline_request()).unwrap();
    let alias = Binding::capture(
        &s.lock().unwrap(),
        crate::visual_runner_experiment::EXECUTION,
        crate::visual_host::SPACE,
        &a.join("."),
    )
    .unwrap();
    assert_eq!(Some(&alias), m.binding.as_ref());
    bind(&mut m, &s, &b).unwrap();
    assert_eq!(
        m.run(s.clone(), &pipeline_request()).unwrap()["textEncodingReused"],
        false
    );
    let e = events.lock().unwrap();
    assert_eq!(e.len(), 2);
    assert_eq!(e[0].execution, e[1].execution);
    assert_ne!(e[0].runner, e[1].runner);
}
#[test]
fn bound_queries_invalid_identity_switch_fails_closed_and_can_retry() {
    let (tmp, s, _) = pipeline_fixture();
    let events = Arc::new(Mutex::new(vec![]));
    let live = Arc::new(AtomicU64::new(0));
    let mut m = BoundQueries::new(binding_factory(events.clone(), live.clone()));
    bind(&mut m, &s, tmp.path()).unwrap();
    let first = m.run(s.clone(), &pipeline_request()).unwrap();
    for (execution, space, path) in [
        (
            "unknown",
            crate::visual_host::SPACE,
            tmp.path().to_path_buf(),
        ),
        (
            crate::visual_runner_experiment::EXECUTION,
            "unknown-space",
            tmp.path().to_path_buf(),
        ),
        (
            crate::visual_runner_experiment::EXECUTION,
            crate::visual_host::SPACE,
            tmp.path().join("missing"),
        ),
    ] {
        assert!(m
            .switch(&s, execution, space, &path, Duration::from_secs(1))
            .is_err());
        assert_eq!(live.load(Ordering::SeqCst), 0);
        assert!(m.binding.is_none());
        assert!(m.run(s.clone(), &pipeline_request()).is_err());
        assert!(m
            .page(&s, &pipeline_page(&first, &pipeline_request()))
            .is_err());
    }
    bind(&mut m, &s, tmp.path()).unwrap();
    assert_eq!(
        m.run(s.clone(), &pipeline_request()).unwrap()["textEncodingReused"],
        false
    );
    assert_eq!(events.lock().unwrap().len(), 2);
}

#[test]
fn bound_queries_switch_timeout_keeps_both_contexts_closed_until_retry() {
    let (ta, a, _) = pipeline_fixture();
    let (tb, b, b_id) = pipeline_fixture();
    let events = Arc::new(Mutex::new(vec![]));
    let mut m = BoundQueries::new(binding_factory(events.clone(), Arc::new(AtomicU64::new(0))));
    bind(&mut m, &a, ta.path()).unwrap();
    m.run(a.clone(), &pipeline_request()).unwrap();
    let old_binding = m.binding.clone();
    // A deliberately uncooperative old query keeps the lifecycle drain pending.
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (release_tx, release_rx) = mpsc::sync_channel(1);
    let query = m.query.clone();
    let store = a.clone();
    let worker = thread::spawn(move || {
        crate::visual_query::run_with(
            store,
            &query,
            &json!({"query":{"text":"uncached"},"retrieval":"local","ranking":"rrf"}),
            |_, _, _| {
                started_tx.send(()).unwrap();
                release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
                Ok(unit_vector())
            },
        )
    });
    started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
    assert!(m
        .switch(
            &b,
            crate::visual_runner_experiment::EXECUTION,
            crate::visual_host::SPACE,
            tb.path(),
            Duration::from_millis(30)
        )
        .is_err());
    assert!(m.run(a.clone(), &pipeline_request()).is_err());
    assert!(m.run(b.clone(), &pipeline_request()).is_err());
    assert_eq!(events.lock().unwrap().len(), 1);
    release_tx.send(()).unwrap();
    assert!(worker.join().unwrap().is_err());
    assert_eq!(old_binding, m.binding);
    bind(&mut m, &b, tb.path()).unwrap();
    assert_eq!(
        m.run(b.clone(), &pipeline_request()).unwrap()["files"][0]["id"],
        b_id
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupStage {
    AssetsHeld,
    CandidateVerified,
    BaseVerified,
    BeforeSpawn,
}
fn startup_check(deadline: Instant, current: &dyn Fn() -> bool) -> Result<()> {
    if Instant::now() >= deadline {
        return Err(err("VISUAL_TIMEOUT", "启动预算已耗尽"));
    }
    if !current() {
        return Err(err("VISUAL_CANCELLED", "启动已取消"));
    }
    Ok(())
}
fn native_bound_factory() -> BoundFactory {
    native_bound_factory_with_hook(Arc::new(|_| {}))
}
fn native_bound_factory_with_hook(hook: Arc<dyn Fn(StartupStage) + Send + Sync>) -> BoundFactory {
    Arc::new(move |binding, serial, current, deadline| {
        use crate::{visual_host, visual_runner_experiment as e};
        if binding.execution != e::EXECUTION || binding.space != visual_host::SPACE || !current() {
            return Err(err("VISUAL_CONTEXT", "执行绑定无效或已取消"));
        }
        startup_check(deadline, current)?;
        let manifest: Value = serde_json::from_slice(visual_host::MANIFEST)
            .map_err(|e| err("VISUAL_CAPABILITY", e))?;
        let mut names = vec!["encoder.manifest.json".to_owned()];
        names.extend(
            manifest["files"]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["path"].as_str().unwrap().to_owned()),
        );
        let mut handles = e::hold_assets(&binding.base, &names)?;
        let names = [
            "manifest.draft.json",
            "runner/entry.py",
            "runner/core.py",
            "runner/read_guard.py",
            "runner/contract.py",
        ]
        .map(str::to_owned);
        handles.extend(e::hold_assets(&binding.runner, &names)?);
        hook(StartupStage::AssetsHeld);
        startup_check(deadline, current)?;
        let descriptor: Value = serde_json::from_slice(
            &std::fs::read(binding.runner.join("manifest.draft.json"))
                .map_err(|e| err("VISUAL_CAPABILITY", e))?,
        )
        .map_err(|e| err("VISUAL_CAPABILITY", e))?;
        if !descriptor.as_object().is_some_and(|_| {
            descriptor["files"].as_array().is_some_and(|f| {
                f.len() == 4
                    && f.iter().all(|v| {
                        v["path"].is_string() && v["bytes"].is_u64() && v["sha256"].is_string()
                    })
            })
        }) {
            return Err(err("VISUAL_CAPABILITY", "候选清单结构无效"));
        }
        e::verify_runner(&binding.runner)?;
        hook(StartupStage::CandidateVerified);
        startup_check(deadline, current)?;
        visual_host::verify(&binding.base, &|| current() && Instant::now() < deadline)?;
        hook(StartupStage::BaseVerified);
        startup_check(deadline, current)?;
        if !current() {
            return Err(err("VISUAL_CANCELLED", "启动已取消"));
        }
        // Python's path guard expects normal local paths, not Win32 extended syntax.
        let normal = |p: &std::path::Path| {
            std::path::PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))
        };
        let base = normal(&binding.base);
        let runner = normal(&binding.runner);
        hook(StartupStage::BeforeSpawn);
        startup_check(deadline, current)?;
        Ok(Box::new(Session::launch_current(
            &base,
            &runner.join("runner/entry.py"),
            &[base.as_os_str(), std::ffi::OsStr::new(e::EXECUTION)],
            serial as i64,
            handles,
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(30)),
            Duration::from_secs(60),
            &|| current(),
        )?))
    })
}
#[test]
fn native_binding_rejects_missing_assets_and_releases_handles() {
    let (tmp, s, _) = pipeline_fixture();
    let mut m = BoundQueries::new(native_bound_factory());
    bind(&mut m, &s, tmp.path()).unwrap();
    let c = m.controller.as_ref().unwrap();
    assert!(c
        .submit("test")
        .unwrap()
        .wait(Duration::from_secs(2))
        .is_err());
    m.controller
        .as_mut()
        .unwrap()
        .pause_and_wait(Duration::from_secs(1))
        .unwrap();
    std::fs::write(
        crate::visual_capability::location(&s.lock().unwrap().root).join("encoder.manifest.json"),
        b"released",
    )
    .unwrap();
}
#[test]
#[ignore = "Explicit isolated copied capability and bound native model startup"]
fn real_bound_native_factory() {
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let tmp = crate::fsops::TmpDir::new();
    let store = crate::db::Store::open(&tmp.path().join("library")).unwrap();
    let target = crate::visual_capability::location(&store.root);
    std::fs::create_dir_all(&target).unwrap();
    let source = repo.join("qa/visual-encoder/private-capability");
    let manifest: Value = serde_json::from_slice(crate::visual_host::MANIFEST).unwrap();
    for name in std::iter::once("encoder.manifest.json").chain(
        manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap()),
    ) {
        let dest = target.join(name);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::copy(source.join(name), dest).unwrap();
    }
    let candidate = tmp.path().join("候选");
    std::fs::create_dir_all(candidate.join("runner")).unwrap();
    let approved = repo.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a");
    for name in [
        "manifest.draft.json",
        "runner/entry.py",
        "runner/core.py",
        "runner/read_guard.py",
        "runner/contract.py",
    ] {
        std::fs::copy(approved.join(name), candidate.join(name)).unwrap();
    }
    let shared = Arc::new(Mutex::new(store));
    let mut m = BoundQueries::new(native_bound_factory());
    bind(&mut m, &shared, &candidate).unwrap();
    let c = m.controller.as_ref().unwrap();
    let a = c
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    let b = c
        .submit("夜晚亮灯的建筑")
        .unwrap()
        .wait(Duration::from_secs(10))
        .unwrap();
    assert_eq!(a["generation"], b["generation"]);
    // Retire before tampering only with the private test copy.
    bind(&mut m, &shared, &candidate).unwrap();
    std::fs::write(candidate.join("runner/core.py"), b"tampered").unwrap();
    assert!(m
        .controller
        .as_ref()
        .unwrap()
        .submit("reject")
        .unwrap()
        .wait(Duration::from_secs(90))
        .is_err());
    m.controller
        .as_mut()
        .unwrap()
        .pause_and_wait(Duration::from_secs(10))
        .unwrap();
    std::fs::copy(
        approved.join("runner/core.py"),
        candidate.join("runner/core.py"),
    )
    .unwrap();
    bind(&mut m, &shared, &candidate).unwrap();
    let restored = m
        .controller
        .as_ref()
        .unwrap()
        .submit("室内楼梯空间")
        .unwrap()
        .wait(Duration::from_secs(90))
        .unwrap();
    assert_eq!(a["vector"], restored["vector"]);
    m.controller.as_mut().unwrap().stop();
    std::fs::write(repo.join("qa/visual-retrieval/rust-native-binding-result.json"),json!({"realBindingStartup":true,"reuse":true,"tamperedCopyRejected":true,"repairRetry":true,"vectorUnchanged":true,"productionChanged":false}).to_string()).unwrap();
}

#[test]
fn bound_pipeline_native_failure_is_error_and_repair_reencodes() {
    let (tmp, s, _) = pipeline_fixture();
    let mut m = BoundQueries::new(native_bound_factory());
    bind(&mut m, &s, tmp.path()).unwrap();
    assert!(m.run(s.clone(), &pipeline_request()).is_err());
    let calls = Arc::new(AtomicU64::new(0));
    m.factory = binding_factory(Arc::new(Mutex::new(vec![])), calls.clone());
    bind(&mut m, &s, tmp.path()).unwrap();
    assert_eq!(
        m.run(s.clone(), &pipeline_request()).unwrap()["textEncodingReused"],
        false
    );
}
#[test]
fn bound_pending_timeout_and_cancel_retire_session() {
    let live = Arc::new(AtomicU64::new(0));
    let b = live.clone();
    let mut c = Controller::new(move |serial, _| {
        b.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(Fake {
            serial,
            live: b.clone(),
        }))
    });
    assert!(c
        .submit("slow")
        .unwrap()
        .wait_current(Duration::from_millis(10), &|| true)
        .unwrap_err()
        .contains("VISUAL_TIMEOUT"));
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    assert_eq!(live.load(Ordering::SeqCst), 0);
    c.resume().unwrap();
    assert!(c
        .submit("slow")
        .unwrap()
        .wait_current(Duration::from_secs(1), &|| false)
        .unwrap_err()
        .contains("VISUAL_CANCELLED"));
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
    assert_eq!(live.load(Ordering::SeqCst), 0);
}
#[test]
fn default_pipeline_keeps_fallback_and_does_not_cache_failure() {
    let (_tmp, s, _) = pipeline_fixture();
    let query = crate::visual_query::Control::default();
    for _ in 0..2 {
        let result =
            crate::visual_query::run_with(s.clone(), &query, &pipeline_request(), |_, _, _| {
                Err(err("TEST_ENCODER", "failure"))
            })
            .unwrap();
        assert_eq!(result["textEncodingReused"], false);
        assert!(result["fallbackReason"]
            .as_str()
            .unwrap()
            .contains("TEST_ENCODER"));
    }
}

#[test]
#[ignore = "Explicit native startup failure and cancellation through query pipeline"]
fn real_bound_query_failures() {
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let tmp = crate::fsops::TmpDir::new();
    let store = crate::db::Store::open(&tmp.path().join("library")).unwrap();
    let target = crate::visual_capability::location(&store.root);
    std::fs::create_dir_all(&target).unwrap();
    let source = repo.join("qa/visual-encoder/private-capability");
    let manifest: Value = serde_json::from_slice(crate::visual_host::MANIFEST).unwrap();
    for name in std::iter::once("encoder.manifest.json").chain(
        manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap()),
    ) {
        let dest = target.join(name);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::copy(source.join(name), dest).unwrap();
    }
    let candidate = tmp.path().join("候选");
    std::fs::create_dir_all(candidate.join("runner")).unwrap();
    let approved = repo.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a");
    for name in [
        "manifest.draft.json",
        "runner/entry.py",
        "runner/core.py",
        "runner/read_guard.py",
        "runner/contract.py",
    ] {
        std::fs::copy(approved.join(name), candidate.join(name)).unwrap();
    }

    let image = tmp.path().join("source.png");
    image::RgbImage::new(8, 8).save(&image).unwrap();
    let mut store = store;
    store
        .add_file(&crate::fsops::inspect(&image).unwrap())
        .unwrap();
    let id: String = store
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    commit_unit_vector(&store, &id);
    let shared = Arc::new(Mutex::new(store));
    let mut m = BoundQueries::new(native_bound_factory());
    bind(&mut m, &shared, &candidate).unwrap();
    std::fs::write(candidate.join("runner/core.py"), b"tampered").unwrap();
    assert!(m.run(shared.clone(), &pipeline_request()).is_err());
    m.controller
        .as_mut()
        .unwrap()
        .pause_and_wait(Duration::from_secs(10))
        .unwrap();
    std::fs::copy(
        approved.join("runner/core.py"),
        candidate.join("runner/core.py"),
    )
    .unwrap();
    let inner = native_bound_factory();
    let (tx, rx) = mpsc::sync_channel(1);
    m.factory = Arc::new(move |b, s, c, deadline| {
        let _ = tx.try_send(());
        inner(b, s, c, deadline)
    });
    bind(&mut m, &shared, &candidate).unwrap();
    let cancel = m.query.clone();
    let library = shared.clone();
    let worker = thread::spawn(move || {
        let result = m.run(library, &pipeline_request());
        (m, result)
    });
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    cancel.cancel();
    let (mut m, result) = worker.join().unwrap();
    assert!(result.unwrap_err().contains("VISUAL_CANCELLED"));
    bind(&mut m, &shared, &candidate).unwrap();
    let result = m.run(shared.clone(), &pipeline_request()).unwrap();
    assert_eq!(result["textEncodingReused"], false);
    assert!(result["fallbackReason"].is_null());
    assert_eq!(
        m.run(shared.clone(), &pipeline_request()).unwrap()["textEncodingReused"],
        true
    );
    m.controller.as_mut().unwrap().stop();
    std::fs::write(repo.join("qa/visual-retrieval/rust-query-errors-result.json"),json!({"tamperErrorPropagated":true,"startupCancelled":true,"repairReencoded":true,"successCached":true,"syntheticImageVector":true,"productionChanged":false}).to_string()).unwrap();
}

#[test]
fn shared_deadline_exhausted_before_submit_never_starts_factory() {
    let calls = Arc::new(AtomicU64::new(0));
    let n = calls.clone();
    let c = Controller::new(move |_, _| {
        n.fetch_add(1, Ordering::SeqCst);
        Err(err("TEST_UNUSED", "must not start"))
    });
    assert!(c.submit_until("x", Instant::now()).is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}
#[test]
fn shared_deadline_factory_consumption_leaves_only_remaining_request_time() {
    struct Slow;
    impl Runner for Slow {
        fn usable(&mut self) -> bool {
            true
        }
        fn request(&mut self, _: &str, current: &dyn Fn() -> bool) -> Result<Value> {
            let start = Instant::now();
            while current() && start.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(1));
            }
            Err(err("TEST_STOP", "deadline reached"))
        }
    }
    let seen = Arc::new(Mutex::new(None));
    let record = seen.clone();
    let mut c = Controller::new_budgeted(move |_, current, deadline| {
        *record.lock().unwrap() = Some(deadline);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(60) && current() {
            thread::sleep(Duration::from_millis(1));
        }
        Ok(Box::new(Slow))
    });
    let deadline = Instant::now() + Duration::from_millis(150);
    assert!(c
        .submit_until("x", deadline)
        .unwrap()
        .wait(Duration::from_secs(2))
        .unwrap_err()
        .contains("VISUAL_TIMEOUT"));
    assert_eq!(*seen.lock().unwrap(), Some(deadline));
    c.pause_and_wait(Duration::from_secs(1)).unwrap();
}
#[test]
fn shared_deadline_pipeline_expiry_rejects_cached_result() {
    let (tmp, s, _) = pipeline_fixture();
    let mut m = BoundQueries::new(binding_factory(
        Arc::new(Mutex::new(vec![])),
        Arc::new(AtomicU64::new(0)),
    ));
    bind(&mut m, &s, tmp.path()).unwrap();
    m.run(s.clone(), &pipeline_request()).unwrap();
    assert!(m
        .run_until(s, &pipeline_request(), Instant::now())
        .unwrap_err()
        .contains("VISUAL_TIMEOUT"));
}

#[test]
fn startup_fault_budget_and_cancel_are_distinct() {
    assert!(startup_check(Instant::now(), &|| true)
        .unwrap_err()
        .contains("VISUAL_TIMEOUT"));
    assert!(
        startup_check(Instant::now() + Duration::from_secs(1), &|| false)
            .unwrap_err()
            .contains("VISUAL_CANCELLED")
    );
}

#[test]
#[ignore = "Explicit startup stage cancellation and held-asset release"]
fn real_startup_fault_stages() {
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let tmp = crate::fsops::TmpDir::new();
    let store = crate::db::Store::open(&tmp.path().join("library")).unwrap();
    let target = crate::visual_capability::location(&store.root);
    std::fs::create_dir_all(&target).unwrap();
    let source = repo.join("qa/visual-encoder/private-capability");
    let manifest: Value = serde_json::from_slice(crate::visual_host::MANIFEST).unwrap();
    for name in std::iter::once("encoder.manifest.json").chain(
        manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap()),
    ) {
        let dest = target.join(name);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::copy(source.join(name), dest).unwrap();
    }
    let candidate = tmp.path().join("候选");
    std::fs::create_dir_all(candidate.join("runner")).unwrap();
    let approved = repo.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a");
    for name in [
        "manifest.draft.json",
        "runner/entry.py",
        "runner/core.py",
        "runner/read_guard.py",
        "runner/contract.py",
    ] {
        std::fs::copy(approved.join(name), candidate.join(name)).unwrap();
    }

    let binding = Binding::capture(
        &store,
        crate::visual_runner_experiment::EXECUTION,
        crate::visual_host::SPACE,
        &candidate,
    )
    .unwrap();
    for stage in [
        StartupStage::AssetsHeld,
        StartupStage::CandidateVerified,
        StartupStage::BaseVerified,
        StartupStage::BeforeSpawn,
    ] {
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let probe = target.join("encoder.manifest.json");
        let held = probe.clone();
        let factory = native_bound_factory_with_hook(Arc::new(move |at| {
            if at == stage {
                assert!(std::fs::OpenOptions::new().write(true).open(&held).is_err());
                flag.store(true, Ordering::SeqCst);
            }
        }));
        let result = factory(
            &binding,
            1,
            &|| !cancelled.load(Ordering::SeqCst),
            Instant::now() + Duration::from_secs(90),
        );
        assert!(result.err().unwrap().contains("VISUAL_CANCELLED"));
        assert!(cancelled.load(Ordering::SeqCst));
        drop(
            std::fs::OpenOptions::new()
                .write(true)
                .open(&probe)
                .unwrap(),
        );
    }
    std::fs::write(repo.join("qa/visual-retrieval/rust-startup-stages-result.json"),json!({"cancelledAtFourStages":true,"assetsHeldAtHook":true,"assetsReleasedAfterFailure":true,"productionChanged":false}).to_string()).unwrap();
}

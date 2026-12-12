use super::*;
#[test]
fn cache_recovery_pauses_jobs_and_changes_running_generation() {
    let d = fsops::TmpDir::new();
    let root = d.path();
    fs::create_dir(root.join("cache")).unwrap();
    recover(root).unwrap();
    let c = database(root).unwrap();
    c.execute(
        "INSERT INTO jobs VALUES('one','@probe','','',8,'running','','',1,1)",
        [],
    )
    .unwrap();
    c.execute(
        "INSERT INTO jobs VALUES('two','file','','',9,'queued','','',1,1)",
        [],
    )
    .unwrap();
    c.execute("UPDATE control SET enabled=1", []).unwrap();
    drop(c);
    recover(root).unwrap();
    let v = status(root).unwrap();
    assert_eq!(v["enabled"], false);
    assert!(v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|j| j["state"] == "interrupted"));
    assert!(v["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|j| j["state"] == "paused"));
    assert!(take(root).unwrap().is_none());
}
#[test]
fn cancellation_and_clear_invalidate_late_results() {
    let d = fsops::TmpDir::new();
    fs::create_dir(d.path().join("cache")).unwrap();
    let c = database(d.path()).unwrap();
    c.execute(
        "INSERT INTO jobs VALUES('one','@probe','','',8,'running','','',1,1)",
        [],
    )
    .unwrap();
    c.execute("UPDATE control SET enabled=1", []).unwrap();
    let job = Job {
        id: "one".into(),
        fid: "@probe".into(),
        revision: "".into(),
        identity: "".into(),
        generation: 8,
    };
    assert!(current(d.path(), &job));
    control(d.path(), "cancel", Some("one")).unwrap();
    assert!(!current(d.path(), &job));
    control(d.path(), "clear", None).unwrap();
    assert_eq!(status(d.path()).unwrap()["total"], 0);
}
#[test]
fn missing_and_forged_capabilities_are_rejected_without_starting_python() {
    let d = fsops::TmpDir::new();
    assert!(verify(d.path())
        .unwrap_err()
        .starts_with("OCR_NOT_INSTALLED"));
    assert!(approved(br#"{"format":1}"#).is_err());
    assert!(!d.path().join("runtime").exists());
}
#[test]
fn corrupted_disposable_cache_recovers_without_touching_originals() {
    let d = fsops::TmpDir::new();
    let root = d.path();
    fs::create_dir(root.join("cache")).unwrap();
    fs::create_dir(root.join("cache/ocr")).unwrap();
    fs::write(
        root.join("cache/ocr/tasks.sqlite"),
        b"synthetic invalid database",
    )
    .unwrap();
    let original = root.join("original.txt");
    fs::write(&original, b"keep").unwrap();
    recover(root).unwrap();
    assert_eq!(status(root).unwrap()["total"], 0);
    assert_eq!(fs::read(original).unwrap(), b"keep");
    assert!(fs::read_dir(root.join("cache/ocr")).unwrap().any(|p| p
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains("corrupt")));
}
#[test]
fn saved_task_source_must_still_match_available_original() {
    let d = fsops::TmpDir::new();
    let mut store = Store::open(&d.path().join("library")).unwrap();
    let path = d.path().join("source.png");
    image::RgbImage::new(16, 16).save(&path).unwrap();
    store
        .add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let f = store.query(&crate::model::Query::default()).unwrap()["files"][0].clone();
    let fid = f["id"].as_str().unwrap().to_owned();
    let f = store.file_metadata(&fid).unwrap();
    let job = Job {
        id: id(),
        fid,
        revision: f.revision,
        identity: f.identity,
        generation: 1,
    };
    assert!(source_current(&store, &job));
    assert!(image(&store, &job).is_ok());
    fs::write(path, b"changed").unwrap();
    assert!(!source_current(&store, &job));
    assert!(image(&store, &job).is_err());
}
#[test]
fn exact_pack_manifest_is_pinned_and_complete() {
    let bytes = include_bytes!("../../workers/tagrove-vision/capability.manifest.json");
    let manifest = approved(bytes).unwrap();
    assert!(manifest
        .files
        .iter()
        .any(|f| f.path == "runtime/python.exe"));
    assert!(
        manifest
            .files
            .iter()
            .filter(|f| f.path.ends_with(".onnx"))
            .count()
            >= 3
    );
    assert!(manifest
        .files
        .iter()
        .any(|f| f.path.ends_with("MODEL_LICENSES.md")));
}
fn queued_fixture() -> (fsops::TmpDir, Store, String) {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let path = d.path().join("queue.png");
    image::RgbImage::new(20, 20).save(&path).unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let fid = s.query(&crate::model::Query::default()).unwrap()["files"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Task-state unit fixture only: execution still requires full manifest/hash validation.
    fs::create_dir(s.root.join("capabilities")).unwrap();
    fs::create_dir(cap_path(&s.root)).unwrap();
    fs::write(cap_path(&s.root).join("manifest.json"), b"test marker").unwrap();
    (d, s, fid)
}
#[test]
fn enqueue_deduplicates_and_explicit_retry_changes_generation() {
    let (_d, s, fid) = queued_fixture();
    recover(&s.root).unwrap();
    let q = json!({"ids":[fid]});
    let a = enqueue(&s, &q).unwrap();
    assert_eq!(a, enqueue(&s, &q).unwrap());
    let first = take(&s.root).unwrap().unwrap();
    assert!(current(&s.root, &first));
    control(&s.root, "cancel", Some(&first.id)).unwrap();
    assert_eq!(resume(&s).unwrap()["resumed"], 1);
    let next = take(&s.root).unwrap().unwrap();
    assert_eq!(first.id, next.id);
    assert_ne!(first.generation, next.generation);
    assert!(!current(&s.root, &first));
    assert!(current(&s.root, &next));
}
#[test]
fn input_is_backend_approved_and_resume_marks_missing_source_failed() {
    let (_d, s, fid) = queued_fixture();
    recover(&s.root).unwrap();
    for q in [
        json!({"ids":[]}),
        json!({"probe":true,"ids":[fid]}),
        json!({"probe":true,"command":"bad"}),
        json!({"ids":["missing-id"]}),
    ] {
        assert!(enqueue(&s, &q).is_err());
    }
    enqueue(&s, &json!({"ids":[fid]})).unwrap();
    recover(&s.root).unwrap();
    s.conn
        .execute("UPDATE files SET removed_at=1 WHERE id=?", [fid])
        .unwrap();
    assert_eq!(resume(&s).unwrap()["failed"], 1);
    assert_eq!(status(&s.root).unwrap()["jobs"][0]["state"], "failed");
}
#[test]
fn paused_and_cleared_cache_never_changes_annotations() {
    let (_d, s, fid) = queued_fixture();
    s.conn
        .execute(
            "UPDATE files SET note='keep annotation',favorite=1 WHERE id=?",
            [&fid],
        )
        .unwrap();
    enqueue(&s, &json!({"ids":[fid]})).unwrap();
    let work = take(&s.root).unwrap().unwrap();
    control(&s.root, "pause", None).unwrap();
    assert!(!current(&s.root, &work));
    control(&s.root, "clear", None).unwrap();
    assert_eq!(status(&s.root).unwrap()["total"], 0);
    let f = s.file(&fid).unwrap();
    assert_eq!(f.note, "keep annotation");
    assert!(f.favorite);
}
#[test]
#[ignore = "Explicit approved pack under repository qa only; runs the real private runtime"]
fn offline_capability_smoke() {
    let input =
        PathBuf::from(std::env::var_os("SHIQIAN_OCR_TEST_PACK").expect("explicit pack required"));
    let qa = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find_map(|p| {
            let qa = p.join("qa/ocr-worker");
            qa.is_dir().then_some(qa)
        })
        .unwrap()
        .canonicalize()
        .unwrap();
    let input = input.canonicalize().unwrap();
    assert!(input.starts_with(&qa));
    let d = fsops::TmpDir::new();
    let root = d.path();
    fs::create_dir(root.join("cache")).unwrap();
    recover(root).unwrap();
    install(root, &input).unwrap();
    let manifest = verify(root).unwrap();
    assert!(manifest.files.len() > 100);
    assert!(install(root, &input).unwrap()["alreadyInstalled"]
        .as_bool()
        .unwrap());
    let cap = cap_path(root);
    let tmp = root.join("cache/ocr/tmp");
    fs::create_dir(&tmp).unwrap();
    let req = Request {
        protocol: 1,
        id: id(),
        generation: 1,
        op: "probe".into(),
        image_png: None,
    };
    let out = worker_protocol::run(&cap, &tmp, &req, Duration::from_secs(60), || true).unwrap();
    assert_eq!(out.kind, "ready");
    let started = std::time::Instant::now();
    assert!(
        worker_protocol::run(&cap, &tmp, &req, Duration::from_millis(1), || true)
            .unwrap_err()
            .starts_with("OCR_TIMEOUT")
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    let started = std::time::Instant::now();
    assert!(
        worker_protocol::run(&cap, &tmp, &req, Duration::from_secs(60), || started
            .elapsed()
            < Duration::from_millis(300))
        .unwrap_err()
        .starts_with("OCR_CANCELLED")
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    fs::write(cap.join("extra.pth"), b"unapproved").unwrap();
    assert!(verify(root).is_err());
    fs::remove_file(cap.join("extra.pth")).unwrap();
    fs::write(cap.join("worker.py"), b"modified").unwrap();
    assert!(verify(root).is_err());
    assert_eq!(install(root, &input).unwrap()["repaired"], true);
    verify(root).unwrap();
}

#[test]
fn cancelled_capability_verification_stops_before_loading_runtime() {
    let d = fsops::TmpDir::new();
    assert!(verify_checked(d.path(), || false)
        .unwrap_err()
        .starts_with("OCR_CANCELLED"));
    assert!(!d.path().join("capabilities").exists());
}

#[test]
fn capability_fingerprint_change_invalidates_cached_outputs_and_pauses() {
    let d = fsops::TmpDir::new();
    fs::create_dir(d.path().join("cache")).unwrap();
    let c = database(d.path()).unwrap();
    c.execute(
        "INSERT INTO jobs VALUES('old','@probe','','',9,'succeeded','','old output',1,1)",
        [],
    )
    .unwrap();
    c.execute("UPDATE meta SET value='previous-capability'", [])
        .unwrap();
    let v = status(d.path()).unwrap();
    assert_eq!(v["enabled"], false);
    assert_eq!(v["jobs"][0]["state"], "interrupted");
    assert_eq!(
        c.query_row("SELECT output FROM jobs WHERE id='old'", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        ""
    );
}

#[test]
fn diagnostics_distinguishes_no_probe_from_failed_and_successful_history() {
    let d = fsops::TmpDir::new();
    fs::create_dir(d.path().join("cache")).unwrap();
    let first = diagnostics(d.path()).unwrap();
    assert!(first["probe"].is_null());
    assert_eq!(first["assets"].as_array().unwrap().len(), 0);
    let c = database(d.path()).unwrap();
    c.execute("INSERT INTO jobs VALUES('probe','@probe','','',1,'failed','OCR_WORKER_FAILED','',1,2)", []).unwrap();
    let failed = diagnostics(d.path()).unwrap();
    assert_eq!(failed["probe"]["state"], "failed");
    assert_eq!(failed["probe"]["error"], "OCR_WORKER_FAILED");
    assert!(failed["probe"]["result"].is_null());
    c.execute("UPDATE jobs SET state='succeeded',error='',updated=3,output=? WHERE id='probe'", [r#"{"format":2,"output":{"engineVersion":"3.10.0","runtimeVersion":"1.31.0"}}"#]).unwrap();
    let passed = diagnostics(d.path()).unwrap();
    assert_eq!(passed["probe"]["state"], "succeeded");
    assert_eq!(passed["probe"]["result"]["output"]["runtimeVersion"], "1.31.0");
    assert_eq!(status(d.path()).unwrap()["total"], 1);
}

#[test]
fn user_switch_blocks_new_work_and_history_survives_cache_clear() {
 let d=fsops::TmpDir::new();let store=Store::open(&d.path().join("library")).unwrap();
 assert!(allowed(&store.root).unwrap());
 set_enabled(&store.root,false).unwrap();assert!(!allowed(&store.root).unwrap());
 assert!(enqueue(&store,&json!({"probe":true})).unwrap_err().contains("OCR_DISABLED"));
 let c=database(&store.root).unwrap();
 c.execute("INSERT INTO jobs VALUES('history','@probe','','',1,'succeeded','','',1,2)",[]).unwrap();
 assert_eq!(history(&store).unwrap().as_array().unwrap().len(),1);
 control(&store.root,"clear",None).unwrap();
 assert_eq!(history(&store).unwrap().as_array().unwrap().len(),1);
 assert_eq!(status(&store.root).unwrap()["total"],0);
 assert!(!allowed(&store.root).unwrap());set_enabled(&store.root,true).unwrap();
 assert!(allowed(&store.root).unwrap());
}

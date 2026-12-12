use super::*;
use crate::visual_runner_experiment as experiment;
#[test]
#[ignore = "Explicit qa Rust interactive session and fault validation"]
fn real_interactive_and_faults() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let root = std::path::PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
    let cap = root.join("qa/visual-encoder/private-capability");
    let bundle = root.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a");
    let manifest: Value = serde_json::from_slice(visual_host::MANIFEST).unwrap();
    let mut names = vec!["encoder.manifest.json".to_owned()];
    names.extend(
        manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["path"].as_str().unwrap().to_owned()),
    );
    let mut handles = experiment::hold_assets(&cap, &names).unwrap();
    let d: Value =
        serde_json::from_slice(&std::fs::read(bundle.join("manifest.draft.json")).unwrap())
            .unwrap();
    let mut names = vec!["manifest.draft.json".to_owned()];
    names.extend(
        d["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("runner/{}", e["path"].as_str().unwrap())),
    );
    handles.extend(experiment::hold_assets(&bundle, &names).unwrap());
    visual_host::verify(&cap, &|| true).unwrap();
    experiment::verify_runner(&bundle).unwrap();
    let mut session = Session::launch(
        &cap,
        &bundle.join("runner/entry.py"),
        &[cap.as_os_str(), std::ffi::OsStr::new(experiment::EXECUTION)],
        81,
        handles,
        Duration::from_secs(30),
        Duration::from_secs(60),
    )
    .unwrap();
    let mut samples = vec![];
    for text in ["室内楼梯空间", "夜晚亮灯的建筑", "室内楼梯空间"] {
        let t = Instant::now();
        let value = session
            .request(text, Duration::from_secs(5), || true)
            .unwrap();
        samples.push(json!({"ms":t.elapsed().as_millis(),"spaceId":value["spaceId"]}));
    }
    session.close();
    assert!(session.child.try_wait().unwrap().is_some());
    assert!(session.threads.is_empty());
    let dir = tempfile::tempdir().unwrap();
    let fault = dir.path().join("fault.py");
    // Ready, then stay silent while the Rust writer/reader are active.
    std::fs::write(&fault,format!("import sys,json,time\nh=json.loads(sys.stdin.readline())\nprint(json.dumps({{'protocol':1,'ready':True,'generation':h['generation'],'spaceId':'{}','executionId':'{}'}}),flush=True)\nsys.stdin.readline()\ntime.sleep(60)\n",visual_host::SPACE,experiment::EXECUTION)).unwrap();
    for cancel in [false, true] {
        let mut s = Session::launch(
            &cap,
            &fault,
            &[],
            82,
            vec![],
            Duration::from_secs(5),
            Duration::from_secs(10),
        )
        .unwrap();
        let start = Instant::now();
        let e = s
            .request("test", Duration::from_millis(150), || {
                !cancel || start.elapsed() < Duration::from_millis(50)
            })
            .unwrap_err();
        assert!(
            e.starts_with(if cancel {
                "VISUAL_CANCELLED"
            } else {
                "VISUAL_TIMEOUT"
            }) || (!cancel && e.starts_with("VISUAL_EOF"))
        );
        assert!(s.child.try_wait().unwrap().is_some());
        assert!(s.threads.is_empty());
    }
    for (name, action) in [
        ("eof", "sys.exit(0)"),
        (
            "oversize",
            "sys.stdout.write('x'*65537);sys.stdout.flush();time.sleep(60)",
        ),
    ] {
        std::fs::write(&fault,format!("import sys,json,time\nh=json.loads(sys.stdin.readline())\nprint(json.dumps({{'protocol':1,'ready':True,'generation':h['generation'],'spaceId':'{}','executionId':'{}'}}),flush=True)\nsys.stdin.readline()\n{}\n",visual_host::SPACE,experiment::EXECUTION,action)).unwrap();
        let mut s = Session::launch(
            &cap,
            &fault,
            &[],
            83,
            vec![],
            Duration::from_secs(5),
            Duration::from_secs(10),
        )
        .unwrap();
        let e = s
            .request("fault", Duration::from_secs(3), || true)
            .unwrap_err();
        assert!(e.starts_with(if name == "eof" {
            "VISUAL_EOF"
        } else {
            "VISUAL_PROTOCOL"
        }));
        assert!(s.child.try_wait().unwrap().is_some());
        assert!(s.threads.is_empty());
    }
    std::fs::write(&fault,format!("import sys,json,time\nh=json.loads(sys.stdin.readline())\nprint(json.dumps({{'protocol':1,'ready':True,'generation':h['generation'],'spaceId':'{}','executionId':'{}'}}),flush=True)\ntime.sleep(60)\n",visual_host::SPACE,experiment::EXECUTION)).unwrap();
    let mut idle = Session::launch(
        &cap,
        &fault,
        &[],
        84,
        vec![],
        Duration::from_secs(3),
        Duration::from_secs(10),
    )
    .unwrap();
    idle.arm(Instant::now() + Duration::from_millis(100));
    thread::sleep(Duration::from_millis(300));
    assert!(idle.child.try_wait().unwrap().is_some());
    idle.close();
    let mut total = Session::launch(
        &cap,
        &fault,
        &[],
        85,
        vec![],
        Duration::from_secs(3),
        Duration::from_secs(1),
    )
    .unwrap();
    thread::sleep(Duration::from_millis(1300));
    assert!(total.child.try_wait().unwrap().is_some());
    total.close();
    std::fs::write(&fault, "import time\ntime.sleep(60)\n").unwrap();
    let start = Instant::now();
    assert!(Session::launch(
        &cap,
        &fault,
        &[],
        86,
        vec![],
        Duration::from_millis(100),
        Duration::from_secs(5)
    )
    .is_err());
    assert!(start.elapsed() < Duration::from_secs(5));
    let result = json!({"readyFirst":true,"interactiveRequests":3,"samples":samples,"timeoutAndCancellationReaped":true,"eofAndOversizeReaped":true,"idleLifetimeAndStartupFaultsReaped":true,"productionChanged":false,"note":"Test-only session; no visual.query registration or production runner approval"});
    std::fs::write(
        root.join("qa/visual-retrieval/rust-session-result.json"),
        result.to_string(),
    )
    .unwrap();
}

#[test]
#[ignore = "Explicit native process startup failures and asset release"]
fn real_startup_fault_processes() {
    let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../")
        .canonicalize()
        .unwrap();
    let cap = std::path::PathBuf::from(
        repo.join("qa/visual-encoder/private-capability")
            .to_string_lossy()
            .trim_start_matches(r"\\?\"),
    );
    let tmp = tempfile::tempdir().unwrap();
    let probe = tmp.path().join("probe");
    std::fs::write(&probe, b"test").unwrap();
    for mode in ["timeout", "cancel", "eof", "wrong-ready"] {
        let pidfile = tmp.path().join(format!("{mode}.pid"));
        let script = tmp.path().join(format!("{mode}.py"));
        let action = match mode {
            "eof" => "sys.exit(0)",
            "wrong-ready" => "print('{}',flush=True);time.sleep(60)",
            _ => "time.sleep(60)",
        };
        std::fs::write(
            &script,
            format!(
                "import os,sys,time
open({},'w').write(str(os.getpid()))
{}
",
                serde_json::to_string(&pidfile.to_string_lossy()).unwrap(),
                action
            ),
        )
        .unwrap();
        let handles =
            crate::visual_runner_experiment::hold_assets(tmp.path(), &["probe".to_owned()])
                .unwrap();
        let result = Session::launch_current(
            &cap,
            &script,
            &[],
            10,
            handles,
            Duration::from_secs(2),
            Duration::from_secs(5),
            &|| {
                mode != "cancel"
                    || !std::fs::read_to_string(&pidfile)
                        .ok()
                        .is_some_and(|s| s.parse::<u32>().is_ok())
            },
        );
        assert!(result.is_err());
        assert!(pidfile.exists(), "fault script must execute");
        let pid: u32 = std::fs::read_to_string(&pidfile).unwrap().parse().unwrap();
        unsafe {
            use windows_sys::Win32::System::Threading::*;
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !handle.is_null() {
                let mut code = 0;
                assert_ne!(GetExitCodeProcess(handle, &mut code), 0);
                assert_ne!(code, 259);
                windows_sys::Win32::Foundation::CloseHandle(handle);
            }
        }
        drop(
            std::fs::OpenOptions::new()
                .write(true)
                .open(&probe)
                .unwrap(),
        );
    }
    std::fs::write(repo.join("qa/visual-retrieval/rust-startup-process-result.json"),serde_json::json!({"startupTimeoutCancelEofAndWrongReadyRejected":true,"childExited":true,"assetReleased":true}).to_string()).unwrap();
}

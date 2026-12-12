//! Test-only Rust host batch experiment. No API or production runner approval.
use crate::{model::*, visual_host, worker_protocol};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    path::Path,
    time::{Duration, Instant},
};
pub(crate) use crate::visual_runner_protocol::{parse, EXECUTION};
pub(crate) fn verify_runner(bundle: &Path) -> Result<()> {
    let raw = std::fs::read(bundle.join("manifest.draft.json"))
        .map_err(|e| err("VISUAL_CAPABILITY", e))?;
    let mut v: Value = serde_json::from_slice(&raw).map_err(|e| err("VISUAL_CAPABILITY", e))?;
    if v["executionId"] != EXECUTION
        || v["embeddingSpaceId"] != visual_host::SPACE
        || v["state"] != "draft-not-executable"
    {
        return Err(err("VISUAL_CAPABILITY", "实验身份不符"));
    }
    v.as_object_mut().unwrap().remove("executionId");
    if format!("{:x}", Sha256::digest(serde_json::to_vec(&v).unwrap())) != EXECUTION {
        return Err(err("VISUAL_CAPABILITY", "实验描述被改动"));
    }
    let mut names = std::collections::HashSet::new();
    for entry in v["files"].as_array().unwrap() {
        let name = entry["path"].as_str().unwrap();
        if name.contains(['/', '\\', ':']) || name == ".." {
            return Err(err("VISUAL_CAPABILITY", "实验路径无效"));
        }
        names.insert(name.to_owned());
        let p = bundle.join("runner").join(name);
        if crate::fsops::is_link(
            &std::fs::symlink_metadata(&p).map_err(|e| err("VISUAL_CAPABILITY", e))?,
        ) {
            return Err(err("VISUAL_CAPABILITY", "实验文件为链接"));
        }
        let data = std::fs::read(p).map_err(|e| err("VISUAL_CAPABILITY", e))?;
        if data.len() as u64 != entry["bytes"].as_u64().unwrap()
            || format!("{:x}", Sha256::digest(data)) != entry["sha256"].as_str().unwrap()
        {
            return Err(err("VISUAL_CAPABILITY", "实验文件校验失败"));
        }
    }
    for entry in
        std::fs::read_dir(bundle.join("runner")).map_err(|e| err("VISUAL_CAPABILITY", e))?
    {
        let entry = entry.map_err(|e| err("VISUAL_CAPABILITY", e))?;
        if !names.remove(&entry.file_name().to_string_lossy().to_string()) {
            return Err(err("VISUAL_CAPABILITY", "实验目录存在额外文件"));
        }
    }
    if !names.is_empty() {
        return Err(err("VISUAL_CAPABILITY", "实验文件缺失"));
    }
    Ok(())
}
#[cfg(windows)]
pub(crate) use crate::visual_runner_assets::hold_assets;
#[cfg(not(windows))]
pub(crate) fn hold_assets(root: &Path, names: &[String]) -> Result<Vec<std::fs::File>> {
    let mut paths = std::collections::BTreeSet::new();
    paths.insert(root.to_path_buf());
    for name in names {
        let p = root.join(name);
        paths.insert(p.clone());
        let mut parent = p.parent();
        while let Some(dir) = parent {
            paths.insert(dir.to_path_buf());
            if dir == root {
                break;
            }
            parent = dir.parent();
        }
    }
    let mut handles = vec![];
    for path in paths {
        let meta = std::fs::symlink_metadata(&path).map_err(|e| err("VISUAL_CAPABILITY", e))?;
        if crate::fsops::is_link(&meta) {
            return Err(err("VISUAL_CAPABILITY", "资产路径不可为链接"));
        }
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1).custom_flags(0x00200000);
            if meta.is_dir() {
                options.access_mode(0x80).custom_flags(0x02200000);
            }
        }
        handles.push(
            options
                .open(path)
                .map_err(|e| err("VISUAL_CAPABILITY", e))?,
        );
    }
    Ok(handles)
}
#[test]
fn ready_generation_identity_extra_and_invalid_vectors_rejected() {
    let mut a = vec![0.; 512];
    a[0] = 1.;
    let ready = json!({"protocol":1,"ready":true,"generation":7,"spaceId":visual_host::SPACE,"executionId":EXECUTION});
    let response = json!({"protocol":1,"id":"0","generation":7,"ok":true,"spaceId":visual_host::SPACE,"executionId":EXECUTION,"vector":a,"truncated":false});
    let bytes = |r: &Value, v: &Value| format!("{r}\n{v}\n").into_bytes();
    assert!(parse(&bytes(&ready, &response), 7, &["a"]).is_ok());
    for field in ["id", "generation", "executionId", "vector"] {
        let mut bad = response.clone();
        bad[field] = json!("bad");
        assert!(parse(&bytes(&ready, &bad), 7, &["a"]).is_err());
    }
    let mut bad = ready.clone();
    bad["generation"] = json!(8);
    assert!(parse(&bytes(&bad, &response), 7, &["a"]).is_err());
    assert!(parse(
        format!("{ready}\n{response}\n{response}\n").as_bytes(),
        7,
        &["a"]
    )
    .is_err());
}
#[test]
#[ignore = "Explicit qa approved-runtime Rust host experiment"]
fn real_batch_and_timeout_reap() {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let base = manifest_dir
        .join(if manifest_dir.ends_with("core-harness") {
            "../../../"
        } else {
            "../"
        })
        .canonicalize()
        .unwrap();
    let base = std::path::PathBuf::from(
        base.to_string_lossy()
            .strip_prefix(r"\\?\")
            .unwrap_or(&base.to_string_lossy())
            .to_string(),
    );
    let cap = base.join("qa/visual-encoder/private-capability");
    let bundle = base.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a");
    let base_manifest: Value = serde_json::from_slice(visual_host::MANIFEST).unwrap();
    let mut names = vec!["encoder.manifest.json".to_string()];
    names.extend(
        base_manifest["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["path"].as_str().unwrap().to_owned()),
    );
    let _base_handles = hold_assets(&cap, &names).unwrap();
    let descriptor: Value =
        serde_json::from_slice(&std::fs::read(bundle.join("manifest.draft.json")).unwrap())
            .unwrap();
    let mut runner_names = vec!["manifest.draft.json".to_string()];
    runner_names.extend(
        descriptor["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("runner/{}", e["path"].as_str().unwrap())),
    );
    let _runner_handles = hold_assets(&bundle, &runner_names).unwrap();
    visual_host::verify(&cap, &|| true).unwrap();
    verify_runner(&bundle).unwrap();
    let temp = tempfile::tempdir().unwrap();
    let entry = bundle.join("runner/entry.py");
    let generation = 71;
    let texts = ["室内楼梯空间", "A glass building", "门"];
    let mut lines = vec![
        json!({"protocol":1,"generation":generation,"leaseMs":60000,"idleMs":30000,"maxRequests":texts.len()}),
    ];
    for (i, text) in texts.iter().enumerate() {
        lines.push(json!({"protocol":1,"id":i.to_string(),"generation":generation,"op":"encodeText","text":text}));
    }
    let start = Instant::now();
    let output = worker_protocol::run_lines_experiment(
        &cap,
        temp.path(),
        &entry,
        &[cap.as_os_str(), std::ffi::OsStr::new(EXECUTION)],
        &lines,
        Duration::from_secs(30),
        || true,
    )
    .unwrap();
    assert_eq!(parse(&output, generation, &texts).unwrap().len(), 3);
    let stall = temp.path().join("stall.py");
    std::fs::write(&stall, "import time\ntime.sleep(60)\n").unwrap();
    let timed = Instant::now();
    assert!(worker_protocol::run_lines_experiment(
        &cap,
        temp.path(),
        &stall,
        &[],
        &[json!({})],
        Duration::from_millis(100),
        || true
    )
    .unwrap_err()
    .starts_with("OCR_TIMEOUT"));
    assert!(timed.elapsed() < Duration::from_secs(5));
    let deadline = Instant::now();
    assert!(worker_protocol::run_lines_experiment(
        &cap,
        temp.path(),
        &stall,
        &[],
        &[json!({})],
        Duration::from_secs(10),
        || deadline.elapsed() < Duration::from_millis(100)
    )
    .unwrap_err()
    .starts_with("OCR_CANCELLED"));
    let record = json!({"batchResponses":3,"batchWallMs":start.elapsed().as_millis(),"timeoutAndCancellationReaped":true,"productionQueryChanged":false,"note":"Test-only fixed batch; ready validated before accepting results, not an interactive ready-first session; Rust-held declared asset handles"});
    std::fs::write(
        base.join("qa/visual-retrieval/rust-runner-batch-result.json"),
        record.to_string(),
    )
    .unwrap();
}

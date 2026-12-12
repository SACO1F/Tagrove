//! Pinned V01 runtime host. No user-supplied command/model or user Python.
use crate::{fsops, model::*, worker_protocol};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::Path,
    time::{Duration, Instant},
};
pub(crate) const MANIFEST: &[u8] =
    include_bytes!("../../workers/tagrove-clip/encoder.manifest.json");
pub const SPACE: &str = "a3db16e2f964b70b39dcef5b648500f2fafea845c6eeda05792b497867963d6e";
fn ordinary(p: &Path) -> Result<()> {
    let m = fs::symlink_metadata(p).map_err(|e| err("VISUAL_CAPABILITY", e))?;
    if fsops::is_link(&m) {
        return Err(err("VISUAL_CAPABILITY", "能力路径不可为链接"));
    }
    Ok(())
}
fn verify_group(cap: &Path, entries: &[&Value], current: &impl Fn() -> bool) -> Result<()> {
    for entry in entries {
        if !current() {
            return Err(err("VISUAL_CANCELLED", "编码已取消"));
        }
        let name = entry["path"].as_str().unwrap();
        let path = cap.join(name);
        let mut parent = path.parent();
        while let Some(p) = parent {
            ordinary(p)?;
            if p == cap {
                break;
            }
            parent = p.parent();
        }
        ordinary(&path)?;
        let mut file = fs::File::open(path).map_err(|e| err("VISUAL_CAPABILITY", e))?;
        if file
            .metadata()
            .map_err(|e| err("VISUAL_CAPABILITY", e))?
            .len()
            != entry["bytes"].as_u64().unwrap()
        {
            return Err(err("VISUAL_CAPABILITY", "能力文件大小变化"));
        }
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 65536];
        loop {
            if !current() {
                return Err(err("VISUAL_CANCELLED", "编码已取消"));
            }
            let n = file
                .read(&mut buffer)
                .map_err(|e| err("VISUAL_CAPABILITY", e))?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if format!("{:x}", hash.finalize()) != entry["sha256"].as_str().unwrap() {
            return Err(err("VISUAL_CAPABILITY", "能力文件校验失败"));
        }
    }
    Ok(())
}
fn verify_files(cap: &Path, entries: &[Value], current: &impl Fn() -> bool) -> Result<()> {
    use std::sync::atomic::{AtomicBool, Ordering};
    if !current() {
        return Err(err("VISUAL_CANCELLED", "编码已取消"));
    }
    // Balance by bytes, so the two large ONNX files do not land in one worker.
    let mut sorted: Vec<_> = entries.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e["bytes"].as_u64().unwrap()));
    let (mut groups, mut bytes) = ([Vec::new(), Vec::new()], [0u64; 2]);
    for entry in sorted {
        let i = usize::from(bytes[1] < bytes[0]);
        bytes[i] += entry["bytes"].as_u64().unwrap();
        groups[i].push(entry);
    }
    let cancelled = AtomicBool::new(false);
    let active = || !cancelled.load(Ordering::SeqCst);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| verify_group(cap, &groups[0], &active));
        let second = scope.spawn(|| verify_group(cap, &groups[1], &active));
        while !first.is_finished() || !second.is_finished() {
            if !current() {
                cancelled.store(true, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // Always join both workers before reporting any failure or cancellation.
        let a = first.join();
        let b = second.join();
        if !current() || cancelled.load(Ordering::SeqCst) {
            return Err(err("VISUAL_CANCELLED", "编码已取消"));
        }
        a.map_err(|_| err("VISUAL_CAPABILITY", "校验线程异常"))??;
        b.map_err(|_| err("VISUAL_CAPABILITY", "校验线程异常"))??;
        Ok(())
    })
}
pub(crate) fn verify(cap: &Path, current: &impl Fn() -> bool) -> Result<()> {
    ordinary(cap)?;
    ordinary(&cap.join("encoder.manifest.json"))?;
    let m = cap.join("encoder.manifest.json");
    if fs::metadata(&m)
        .map_err(|e| err("VISUAL_CAPABILITY", e))?
        .len()
        != MANIFEST.len() as u64
        || fs::read(m).map_err(|e| err("VISUAL_CAPABILITY", e))? != MANIFEST
    {
        return Err(err("VISUAL_CAPABILITY", "能力清单与批准指纹不符"));
    }
    let manifest: Value =
        serde_json::from_slice(MANIFEST).map_err(|e| err("VISUAL_CAPABILITY", e))?;
    let mut names = HashSet::from(["encoder.manifest.json".to_string()]);
    let entries = manifest["files"].as_array().unwrap();
    for entry in entries {
        names.insert(entry["path"].as_str().unwrap().to_owned());
    }
    verify_files(cap, entries, current)?;
    let mut dirs = vec![cap.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(dir).map_err(|e| err("VISUAL_CAPABILITY", e))? {
            let item = item.map_err(|e| err("VISUAL_CAPABILITY", e))?;
            ordinary(&item.path())?;
            if item
                .file_type()
                .map_err(|e| err("VISUAL_CAPABILITY", e))?
                .is_dir()
            {
                dirs.push(item.path());
            } else {
                let n = item
                    .path()
                    .strip_prefix(cap)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if !names.contains(&n) {
                    return Err(err("VISUAL_CAPABILITY", "能力目录有额外文件"));
                }
            }
        }
    }
    Ok(())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    protocol: u32,
    id: String,
    generation: i64,
    ok: bool,
    result: Option<Output>,
    error: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Output {
    space_id: String,
    dimension: usize,
    side: String,
    vector: Vec<f64>,
    truncated: bool,
    elapsed_ms: f64,
    runtime: String,
    provider: String,
}
fn parse(bytes: &[u8], id: &str, generation: i64) -> Result<Value> {
    parse_side(bytes, id, generation, "text")
}
fn parse_side(bytes: &[u8], id: &str, generation: i64, side: &str) -> Result<Value> {
    if bytes.len() > 65536 || !bytes.ends_with(b"\n") {
        return Err(err("VISUAL_PROTOCOL", "响应大小无效"));
    }
    let r: Response = serde_json::from_slice(bytes).map_err(|e| err("VISUAL_PROTOCOL", e))?;
    if r.protocol != 1 || r.id != id || r.generation != generation || !r.ok || r.error.is_some() {
        return Err(err("VISUAL_PROTOCOL", "响应身份或状态无效"));
    }
    let out = r.result.ok_or_else(|| err("VISUAL_PROTOCOL", "缺少向量"))?;
    let norm = out.vector.iter().map(|v| v * v).sum::<f64>();
    if out.space_id != SPACE
        || out.dimension != 512
        || out.side != side
        || out.vector.len() != 512
        || out.vector.iter().any(|v| !v.is_finite())
        || (norm - 1.).abs() > 0.0002
        || !out.elapsed_ms.is_finite()
        || out.elapsed_ms < 0.
        || out.runtime != "1.31.0"
        || out.provider != "CPUExecutionProvider"
    {
        return Err(err("VISUAL_PROTOCOL", "向量空间或数值无效"));
    }
    Ok(json!({"spaceId":SPACE,"vector":out.vector,"truncated":out.truncated,"dimension":512}))
}
pub(crate) fn encode_text(
    cap: &Path,
    text: &str,
    generation: i64,
    current: impl Fn() -> bool,
) -> Result<Value> {
    if !current() {
        return Err(err("VISUAL_CANCELLED", "编码已取消"));
    }
    if text.chars().count() > 8192 || generation < 0 {
        return Err(err("INVALID_INPUT", "视觉文本超限"));
    }
    let start = Instant::now();
    let alive = || current() && start.elapsed() < Duration::from_secs(90);
    verify(cap, &alive)?;
    let temp = tempfile::tempdir().map_err(|e| err("VISUAL_STORAGE", e))?;
    let id = crate::model::id();
    let request = json!({"protocol":1,"id":id,"generation":generation,"spaceId":SPACE,"op":"encodeText","text":text});
    let bytes = worker_protocol::run_json(
        cap,
        temp.path(),
        &request,
        Duration::from_secs(90).saturating_sub(start.elapsed()),
        alive,
    )?;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "编码已取消"));
    }
    parse(&bytes, &id, generation)
}
pub(crate) fn encode_image(
    cap: &Path,
    png: &[u8],
    generation: i64,
    current: impl Fn() -> bool,
) -> Result<Value> {
    use base64::Engine;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "编码已取消"));
    }
    if generation < 0 || png.len() > 8 * 1024 * 1024 {
        return Err(err("VISUAL_LIMIT", "图片输入超限"));
    }
    let (w, h) =
        image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png)
            .into_dimensions()
            .map_err(|e| err("VISUAL_SOURCE", e))?;
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 40_000_000 {
        return Err(err("VISUAL_LIMIT", "图片像素超限"));
    }
    let start = Instant::now();
    let alive = || current() && start.elapsed() < Duration::from_secs(90);
    verify(cap, &alive)?;
    let temp = tempfile::tempdir().map_err(|e| err("VISUAL_STORAGE", e))?;
    let id = crate::model::id();
    let request = json!({"protocol":1,"id":id,"generation":generation,"spaceId":SPACE,"op":"encodeImage","imagePng":base64::engine::general_purpose::STANDARD.encode(png)});
    let bytes = worker_protocol::run_json(
        cap,
        temp.path(),
        &request,
        Duration::from_secs(90).saturating_sub(start.elapsed()),
        alive,
    )?;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "编码已取消"));
    }
    parse_side(&bytes, &id, generation, "image")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_verification_checks_all_bytes_and_joins_on_cancel() {
        let d = crate::fsops::TmpDir::new();
        let mut entries = vec![];
        for (name, bytes) in [
            ("a", b"alpha".as_slice()),
            ("b", b"bravo".as_slice()),
            ("c", b"charlie".as_slice()),
        ] {
            fs::write(d.path().join(name), bytes).unwrap();
            entries.push(json!({"path":name,"bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(bytes))}));
        }
        verify_files(d.path(), &entries, &|| true).unwrap();
        // Same-length corruption must fail on either worker, including the small tail.
        for name in ["a", "b", "c"] {
            let path = d.path().join(name);
            let saved = fs::read(&path).unwrap();
            fs::write(&path, vec![0; saved.len()]).unwrap();
            assert!(verify_files(d.path(), &entries, &|| true).is_err());
            fs::write(path, saved).unwrap();
        }
        let calls = std::cell::Cell::new(0);
        assert!(verify_files(d.path(), &entries, &|| {
            calls.set(calls.get() + 1);
            calls.get() < 2
        })
        .unwrap_err()
        .starts_with("VISUAL_CANCELLED"));
        // Scoped workers have all exited, and a fresh verification still works.
        verify_files(d.path(), &entries, &|| true).unwrap();
        fs::remove_file(d.path().join("c")).unwrap();
        assert!(verify_files(d.path(), &entries, &|| true).is_err());
    }
    #[test]
    fn response_identity_space_and_vector_guards() {
        let mut vector = vec![0.; 512];
        vector[0] = 1.;
        let valid = json!({"protocol":1,"id":"check","generation":2,"ok":true,"error":null,"result":{"spaceId":SPACE,"dimension":512,"side":"text","vector":vector,"truncated":false,"elapsedMs":1.,"runtime":"1.31.0","provider":"CPUExecutionProvider"}});
        let bytes = |v: &Value| format!("{v}\n").into_bytes();
        assert!(parse(&bytes(&valid), "check", 2).is_ok());
        for mode in 0..6 {
            let mut v = valid.clone();
            match mode {
                0 => v["id"] = json!("stale"),
                1 => v["generation"] = json!(1),
                2 => v["result"]["spaceId"] = json!("other"),
                3 => v["result"]["dimension"] = json!(511),
                4 => v["result"]["vector"] = json!(vec![0.; 512]),
                _ => v["result"]["unexpected"] = json!(true),
            };
            assert!(parse(&bytes(&v), "check", 2).is_err());
        }
    }
    #[test]
    fn invalid_protocol_and_cancel_before_start() {
        assert!(parse(b"{}\n", "id", 1).is_err());
        let d = crate::fsops::TmpDir::new();
        assert!(encode_text(d.path(), "abc", 1, || false).is_err());
        assert!(encode_text(d.path(), &"x".repeat(8193), 1, || true).is_err());
    }
    #[test]
    #[ignore = "Explicit qa pinned capability only"]
    fn real_private_text_host() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cap = if root.ends_with("core-harness") {
            root.join("../../../qa/visual-encoder/private-capability")
        } else {
            root.join("../qa/visual-encoder/private-capability")
        };
        let result = encode_text(&cap, "白色混凝土建筑外墙", 7, || true).unwrap();
        assert_eq!(result["vector"].as_array().unwrap().len(), 512);
    }
}

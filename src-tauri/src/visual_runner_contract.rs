//! Pinned runner contract validation only. Registry identifies the opt-in runtime; no automatic execution API.
use crate::{model::*, visual_host};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};
pub(crate) const ENABLED: bool = true;
pub(crate) const ID: &str = "text-lease-v1";
const PIN: &str = "ebda5251b9d328757de1ec5772ca27df57ab16383eb8e6656e43d6a7f0955170";
const CONTRACT: &[u8] = include_bytes!("../manifests/text-runner-v1.json");
const FILES: [&str; 4] = ["contract.py", "core.py", "entry.py", "read_guard.py"];
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Manifest {
    format: u32,
    kind: String,
    runner_id: String,
    target: String,
    execution_id: String,
    base_manifest_sha256: String,
    runtime_descriptor_sha256: String,
    embedding_space_id: String,
    protocol: String,
    entry: String,
    files: Vec<Entry>,
    limits: Limits,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    path: String,
    bytes: u64,
    sha256: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Limits {
    max_requests: u32,
    lease_ms: u64,
    idle_ms: u64,
    memory_bytes: u64,
}
fn reject(message: impl std::fmt::Display) -> String {
    err("VISUAL_RUNNER_INVALID", message)
}
fn parse(id: &str, raw: &[u8]) -> Result<Manifest> {
    if id != ID || raw.len() > 65536 {
        return Err(reject("未知 runner 或清单过大"));
    }
    let m: Manifest = serde_json::from_slice(raw).map_err(reject)?;
    if format!("{:x}", Sha256::digest(raw)) != PIN {
        return Err(reject("清单不在编译信任登记中"));
    }
    if m.format != 1
        || m.kind != "shiqian-text-runner"
        || m.runner_id != ID
        || m.target != "windows-x64"
        || m.execution_id != "c4264f8a67f65f4d3a45857647f33be521818143a19b7fbcd0fa202cb6aef1d6"
        || m.base_manifest_sha256 != format!("{:x}", Sha256::digest(visual_host::MANIFEST))
        || m.embedding_space_id != visual_host::SPACE
        || m.protocol != "visual-text-lease/1"
        || m.entry != "entry.py"
        || m.files.len() != FILES.len()
        || m.files.iter().zip(FILES).any(|(f, name)| {
            f.path != name
                || f.bytes > 65536
                || f.sha256.len() != 64
                || !f
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        || m.limits.max_requests != 16
        || m.limits.lease_ms != 60000
        || m.limits.idle_ms != 30000
        || m.limits.memory_bytes != 1073741824
    {
        return Err(reject("绑定或协议约束不符"));
    }
    Ok(m)
}
fn ordinary(p: &Path, dir: bool) -> Result<()> {
    let m = fs::symlink_metadata(p).map_err(reject)?;
    if crate::fsops::is_link(&m) || if dir { !m.is_dir() } else { !m.is_file() } {
        return Err(reject("资产类型无效或为链接"));
    }
    Ok(())
}
fn exact_dir(p: &Path, names: &[&str]) -> Result<()> {
    ordinary(p, true)?;
    let mut actual = fs::read_dir(p)
        .map_err(reject)?
        .map(|e| e.map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<Vec<_>>>()
        .map_err(reject)?;
    actual.sort();
    let mut expected = names.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    expected.sort();
    if actual != expected {
        return Err(reject("目录包含额外、缺失或大小写不符资产"));
    }
    Ok(())
}
/// Validates a staged directory. Does not hold files or grant permission to execute.
pub(crate) fn verify_staged(id: &str, root: &Path, current: &dyn Fn() -> bool) -> Result<()> {
    if !current() {
        return Err(err("VISUAL_CANCELLED", "校验取消"));
    }
    exact_dir(
        root,
        &["runner.manifest.json", "manifest.draft.json", "runner"],
    )?;
    let descriptor = root.join("runner.manifest.json");
    ordinary(&descriptor, false)?;
    let mut raw = Vec::new();
    fs::File::open(descriptor)
        .map_err(reject)?
        .take(65537)
        .read_to_end(&mut raw)
        .map_err(reject)?;
    let m = parse(id, &raw)?;
    let descriptor = root.join("manifest.draft.json");
    ordinary(&descriptor, false)?;
    let mut raw = Vec::new();
    fs::File::open(descriptor)
        .map_err(reject)?
        .take(65537)
        .read_to_end(&mut raw)
        .map_err(reject)?;
    if raw.len() > 65536 || format!("{:x}", Sha256::digest(&raw)) != m.runtime_descriptor_sha256 {
        return Err(reject("运行描述指纹变化"));
    }

    let runner = root.join("runner");
    exact_dir(&runner, &FILES)?;
    for e in m.files {
        if !current() {
            return Err(err("VISUAL_CANCELLED", "校验取消"));
        }
        let p = runner.join(e.path);
        ordinary(&p, false)?;
        let mut f = fs::File::open(p).map_err(reject)?;
        if f.metadata().map_err(reject)?.len() != e.bytes {
            return Err(reject("资产长度变化"));
        }
        let mut hash = Sha256::new();
        let mut total = 0u64;
        let mut buf = [0u8; 8192];
        loop {
            if !current() {
                return Err(err("VISUAL_CANCELLED", "校验取消"));
            }
            let n = f.read(&mut buf).map_err(reject)?;
            if n == 0 {
                break;
            }
            total += n as u64;
            if total > e.bytes {
                return Err(reject("资产读取超限"));
            }
            hash.update(&buf[..n]);
        }
        if total != e.bytes || format!("{:x}", hash.finalize()) != e.sha256 {
            return Err(reject("资产指纹变化"));
        }
    }
    if !current() {
        return Err(err("VISUAL_CANCELLED", "校验取消"));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registered_contract_is_bound_and_opt_in() {
        parse(ID, CONTRACT).unwrap();
        assert!(ENABLED);
        assert!(parse("unknown", CONTRACT).is_err());
    }
    #[test]
    fn strict_json_and_draft_rejection() {
        for raw in [
            b"{}".as_slice(),
            b"[]",
            b"null",
            b"{\"format\":1,\"format\":1}",
        ] {
            assert!(parse(ID, raw).is_err());
        }
        let mut m: serde_json::Value = serde_json::from_slice(CONTRACT).unwrap();
        m["state"] = "draft-not-executable".into();
        assert!(parse(ID, &serde_json::to_vec(&m).unwrap()).is_err());
    }
    #[test]
    fn mutations_cannot_self_authorize() {
        let original: serde_json::Value = serde_json::from_slice(CONTRACT).unwrap();
        for (key, value) in [
            ("executionId", "unknown"),
            ("baseManifestSha256", "wrong"),
            ("embeddingSpaceId", "wrong"),
            ("target", "linux-x64"),
            ("entry", "../escape.py"),
        ] {
            let mut m = original.clone();
            m[key] = value.into();
            assert!(parse(ID, &serde_json::to_vec(&m).unwrap()).is_err());
        }
        for path in [
            "../escape.py",
            "C:/escape.py",
            "core.py:stream",
            "CORE.PY",
            "entry.py",
        ] {
            let mut m = original.clone();
            m["files"][0]["path"] = path.into();
            assert!(parse(ID, &serde_json::to_vec(&m).unwrap()).is_err());
        }
        let mut m = original.clone();
        m["limits"]["maxRequests"] = 17.into();
        assert!(parse(ID, &serde_json::to_vec(&m).unwrap()).is_err());
        let mut m = original.clone();
        m["files"][0]["extra"] = true.into();
        assert!(parse(ID, &serde_json::to_vec(&m).unwrap()).is_err());
    }
    #[test]
    fn staging_missing_extra_and_cancellation_rejected() {
        let t = tempfile::tempdir().unwrap();
        assert!(verify_staged(ID, t.path(), &|| true).is_err());
        fs::write(t.path().join("runner.manifest.json"), CONTRACT).unwrap();
        fs::create_dir(t.path().join("runner")).unwrap();
        assert!(verify_staged(ID, t.path(), &|| true).is_err());
        assert!(verify_staged(ID, t.path(), &|| false)
            .unwrap_err()
            .contains("VISUAL_CANCELLED"));
    }
    #[test]
    #[ignore = "Explicit approved runner staging and same-length tamper validation"]
    fn real_staged_runner() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../")
            .canonicalize()
            .unwrap();
        let source =
            repo.join("qa/visual-retrieval/relocatable-runner-2026-10-29/candidate-a/runner");
        let t = tempfile::tempdir().unwrap();
        fs::create_dir(t.path().join("runner")).unwrap();
        fs::write(t.path().join("runner.manifest.json"), CONTRACT).unwrap();
        fs::write(
            t.path().join("manifest.draft.json"),
            include_bytes!("../manifests/text-runner-runtime-v1.json"),
        )
        .unwrap();
        for name in FILES {
            fs::copy(source.join(name), t.path().join("runner").join(name)).unwrap();
        }
        verify_staged(ID, t.path(), &|| true).unwrap();
        let file = t.path().join("runner/core.py");
        let original = fs::read(&file).unwrap();
        let mut altered = original.clone();
        altered[0] ^= 1;
        fs::write(&file, &altered).unwrap();
        assert!(verify_staged(ID, t.path(), &|| true).is_err());
        fs::write(&file, original).unwrap();
        fs::write(t.path().join("runner/extra.py"), b"extra").unwrap();
        assert!(verify_staged(ID, t.path(), &|| true).is_err());
    }
}

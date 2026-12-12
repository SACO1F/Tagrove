//! Separate pinned text-runner package; never enables a session.
use crate::{model::*, visual_runner_contract as contract};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
const NAMES: [&str; 6] = [
    "runner.manifest.json",
    "manifest.draft.json",
    "runner/contract.py",
    "runner/core.py",
    "runner/entry.py",
    "runner/read_guard.py",
];
pub(crate) fn location(root: &Path) -> PathBuf {
    root.join("capabilities/text-runner").join(contract::ID)
}
fn directory(p: &Path) -> Result<()> {
    if !p.exists() {
        fs::create_dir(p).map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    let m = fs::symlink_metadata(p).map_err(|e| err("VISUAL_STORAGE", e))?;
    if !m.is_dir() || crate::fsops::is_link(&m) {
        return Err(err("VISUAL_STORAGE", "执行目录不可为链接或文件"));
    }
    Ok(())
}
pub(crate) fn status(root: &Path) -> Value {
    json!({"available":cfg!(windows)&&contract::ENABLED,"installed":location(root).join("runner.manifest.json").is_file(),"autoEnable":false})
}
pub(crate) fn install(root: &Path, archive: &Path) -> Result<Value> {
    directory(root)?;
    directory(&root.join("capabilities"))?;
    let parent = root.join("capabilities/text-runner");
    directory(&parent)?;
    let f = fs::File::open(archive).map_err(|e| err("VISUAL_RUNNER_INVALID", e))?;
    if f.metadata()
        .map_err(|e| err("VISUAL_RUNNER_INVALID", e))?
        .len()
        > 1048576
    {
        return Err(err("VISUAL_RUNNER_INVALID", "执行包超过上限"));
    }
    let mut zip = zip::ZipArchive::new(f).map_err(|e| err("VISUAL_RUNNER_INVALID", e))?;
    if zip.len() != NAMES.len() {
        return Err(err("VISUAL_RUNNER_INVALID", "执行包条目数量错误"));
    }
    let mut seen = std::collections::HashSet::new();
    for i in 0..zip.len() {
        let f = zip
            .by_index(i)
            .map_err(|e| err("VISUAL_RUNNER_INVALID", e))?;
        let name = f.name().map_err(|e| err("VISUAL_RUNNER_INVALID", e))?.into_owned();
        if !NAMES.contains(&name.as_str())
            || !seen.insert(name.clone())
            || f.is_dir()
            || f.size() > 65536
            || f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
        {
            return Err(err("VISUAL_RUNNER_INVALID", "执行包含非法条目"));
        }
    }
    let stage = tempfile::Builder::new()
        .prefix("runner-install-")
        .tempdir_in(&parent)
        .map_err(|e| err("VISUAL_STORAGE", e))?;
    fs::create_dir(stage.path().join("runner")).map_err(|e| err("VISUAL_STORAGE", e))?;
    for name in NAMES {
        let mut bytes = vec![];
        zip.by_name(name)
            .map_err(|e| err("VISUAL_RUNNER_INVALID", e))?
            .take(65537)
            .read_to_end(&mut bytes)
            .map_err(|e| err("VISUAL_RUNNER_INVALID", e))?;
        if bytes.len() > 65536 {
            return Err(err("VISUAL_RUNNER_INVALID", "执行文件过大"));
        }
        fs::write(stage.path().join(name), bytes).map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    contract::verify_staged(contract::ID, stage.path(), &|| true)?;
    let target = location(root);
    let backup = parent.join(format!("{}.replaced-{}", contract::ID, id()));
    let replaced = target.exists();
    if replaced {
        directory(&target)?;
        fs::rename(&target, &backup).map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    if let Err(e) = fs::rename(stage.path(), &target) {
        if replaced {
            let _ = fs::rename(&backup, &target);
        }
        return Err(err("VISUAL_STORAGE", e));
    }
    Ok(json!({"installed":true,"enabled":false,"runnerId":contract::ID}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_archive_never_publishes() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("bad");
        fs::write(&p, b"bad").unwrap();
        assert!(install(t.path(), &p).is_err());
        assert!(!location(t.path()).exists());
    }
    #[test]
    #[ignore = "Explicit pinned runner package installation only"]
    fn real_runner_pack_install() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../")
            .canonicalize()
            .unwrap();
        let t = tempfile::tempdir().unwrap();
        let pack = repo.join("qa/visual-retrieval/artifacts/text-lease-v1.sqrunnerpack");
        install(t.path(), &pack).unwrap();
        contract::verify_staged(contract::ID, &location(t.path()), &|| true).unwrap();
        install(t.path(), &pack).unwrap();
        assert_eq!(status(t.path())["autoEnable"], false);
    }
    #[test]
    fn unknown_duplicate_and_traversal_zip_entries_rejected() {
        use std::io::Write;
        let t = tempfile::tempdir().unwrap();
        for bad in ["../escape.py", "runner/CORE.py", "runner/evil.py"] {
            let archive = t.path().join("bad.zip");
            let file = fs::File::create(&archive).unwrap();
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default();
            for (index, name) in NAMES.iter().enumerate() {
                zip.start_file(if index == 0 { bad } else { name }, options)
                    .unwrap();
                zip.write_all(b"bad").unwrap();
            }
            zip.finish().unwrap();
            if bad == "runner/evil.py" {
                // The ZIP writer rejects duplicates itself. Alter equal-length names
                // in the completed local/central headers to exercise the reader.
                let mut raw = fs::read(&archive).unwrap();
                let from = b"runner/evil.py";
                let to = b"runner/core.py";
                for i in 0..=raw.len() - from.len() {
                    if &raw[i..i + from.len()] == from {
                        raw[i..i + from.len()].copy_from_slice(to);
                    }
                }
                fs::write(&archive, raw).unwrap();
            }

            assert!(install(t.path(), &archive).is_err());
            assert!(!location(t.path()).exists());
        }
        assert!(!t.path().join("escape.py").exists());
    }
}

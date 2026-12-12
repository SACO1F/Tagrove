//! Atomic, pinned visual capability installation. Does not install OCR or write library data.
use crate::{fsops, model::*, visual_host};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
fn safe_dir(p: &Path) -> Result<()> {
    if p.exists() {
        let m = fs::symlink_metadata(p).map_err(|e| err("VISUAL_STORAGE", e))?;
        if !m.is_dir() || fsops::is_link(&m) {
            return Err(err("VISUAL_STORAGE", "能力目录不可为链接或普通文件"));
        }
    } else {
        fs::create_dir(p).map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    Ok(())
}
pub fn location(root: &Path) -> PathBuf {
    root.join("capabilities/visual").join(visual_host::SPACE)
}
pub fn status(root: &Path) -> Value {
    json!({"spaceId":visual_host::SPACE,"installed":location(root).join("encoder.manifest.json").is_file(),"verified":false,"verificationRequired":true,"desktopSearchIntegrated":false})
}
pub fn verify(root: &Path) -> Result<Value> {
    safe_dir(root)?;
    let parent = root.join("capabilities");
    safe_dir(&parent)?;
    safe_dir(&parent.join("visual"))?;
    visual_host::verify(&location(root), &|| true)?;
    Ok(json!({"spaceId":visual_host::SPACE,"installed":true,"verified":true}))
}
pub fn install(root: &Path, path: &Path) -> Result<Value> {
    safe_dir(root)?;
    let parent = root.join("capabilities");
    safe_dir(&parent)?;
    let parent = parent.join("visual");
    safe_dir(&parent)?;
    let input = fs::File::open(path).map_err(|e| err("VISUAL_PACK_INVALID", e))?;
    if input
        .metadata()
        .map_err(|e| err("VISUAL_PACK_INVALID", e))?
        .len()
        > 1024 * 1024 * 1024
    {
        return Err(err("VISUAL_PACK_INVALID", "能力包超过 1 GiB"));
    }
    let mut z = zip::ZipArchive::new(input).map_err(|e| err("VISUAL_PACK_INVALID", e))?;
    let m: Value =
        serde_json::from_slice(visual_host::MANIFEST).map_err(|e| err("VISUAL_PACK_INVALID", e))?;
    let files = m["files"].as_array().unwrap();
    let mut bytes = Vec::new();
    z.by_name("encoder.manifest.json")
        .map_err(|e| err("VISUAL_PACK_INVALID", e))?
        .take(visual_host::MANIFEST.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| err("VISUAL_PACK_INVALID", e))?;
    if bytes != visual_host::MANIFEST || z.len() != files.len() + 1 {
        return Err(err("VISUAL_PACK_INVALID", "能力包与批准清单不符"));
    }
    let mut names = std::collections::HashSet::new();
    for i in 0..z.len() {
        let f = z.by_index(i).map_err(|e| err("VISUAL_PACK_INVALID", e))?;
        let name = f.name().map_err(|e| err("VISUAL_PACK_INVALID", e))?.into_owned();
        if !names.insert(name.clone())
            || f.is_dir()
            || f.unix_mode().is_some_and(|v| v & 0o170000 == 0o120000)
            || (name != "encoder.manifest.json"
                && !files.iter().any(|x| x["path"].as_str() == Some(name.as_str())))
        {
            return Err(err("VISUAL_PACK_INVALID", "能力包含额外、重复或链接条目"));
        }
    }
    let target = location(root);
    if target.exists() {
        safe_dir(&target)?;
        if visual_host::verify(&target, &|| true).is_ok() {
            return Ok(
                json!({"installed":true,"alreadyInstalled":true,"spaceId":visual_host::SPACE}),
            );
        }
    }
    let temp = tempfile::Builder::new()
        .prefix("visual-install-")
        .tempdir_in(&parent)
        .map_err(|e| err("VISUAL_STORAGE", e))?;
    for item in files {
        let name = item["path"].as_str().unwrap();
        let size = item["bytes"].as_u64().unwrap();
        let mut entry = z.by_name(name).map_err(|e| err("VISUAL_PACK_INVALID", e))?;
        if entry.size() != size {
            return Err(err("VISUAL_PACK_INVALID", "能力文件大小不符"));
        }
        let dest = temp.path().join(name);
        fs::create_dir_all(dest.parent().unwrap()).map_err(|e| err("VISUAL_STORAGE", e))?;
        let mut file = fs::File::options()
            .create_new(true)
            .write(true)
            .open(dest)
            .map_err(|e| err("VISUAL_STORAGE", e))?;
        let mut hash = Sha256::new();
        let mut left = size;
        let mut buffer = [0u8; 65536];
        loop {
            let n = entry
                .read(&mut buffer)
                .map_err(|e| err("VISUAL_PACK_INVALID", e))?;
            if n == 0 {
                break;
            }
            left = left
                .checked_sub(n as u64)
                .ok_or_else(|| err("VISUAL_PACK_INVALID", "解压超限"))?;
            hash.update(&buffer[..n]);
            file.write_all(&buffer[..n])
                .map_err(|e| err("VISUAL_STORAGE", e))?;
        }
        if left != 0 || format!("{:x}", hash.finalize()) != item["sha256"].as_str().unwrap() {
            return Err(err("VISUAL_PACK_INVALID", "能力文件校验失败"));
        }
        file.sync_all().map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    let mut f = fs::File::create(temp.path().join("encoder.manifest.json"))
        .map_err(|e| err("VISUAL_STORAGE", e))?;
    f.write_all(visual_host::MANIFEST)
        .map_err(|e| err("VISUAL_STORAGE", e))?;
    f.sync_all().map_err(|e| err("VISUAL_STORAGE", e))?;
    drop(f);
    let repaired = target.exists();
    if repaired {
        let checked = target
            .canonicalize()
            .map_err(|e| err("VISUAL_STORAGE", e))?;
        let base = parent
            .canonicalize()
            .map_err(|e| err("VISUAL_STORAGE", e))?;
        if checked.parent() != Some(base.as_path()) {
            return Err(err("VISUAL_STORAGE", "能力目录越界"));
        }
        fs::rename(
            &target,
            parent.join(format!("{}.replaced-{}", visual_host::SPACE, id())),
        )
        .map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    fs::rename(temp.path(), target).map_err(|e| err("VISUAL_STORAGE", e))?;
    Ok(
        json!({"installed":true,"alreadyInstalled":false,"repaired":repaired,"spaceId":visual_host::SPACE}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_state_and_wrong_archive_do_not_publish() {
        let d = fsops::TmpDir::new();
        assert_eq!(status(d.path())["installed"], false);
        let p = d.path().join("wrong.zip");
        fs::write(&p, b"invalid").unwrap();
        assert!(install(d.path(), &p).is_err());
        assert!(!location(d.path()).exists());
    }
    #[test]
    fn reject_forged_manifest() {
        let d = fsops::TmpDir::new();
        let p = d.path().join("forged.zip");
        {
            let file = fs::File::create(&p).unwrap();
            let mut z = zip::ZipWriter::new(file);
            z.start_file(
                "encoder.manifest.json",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            z.write_all(b"{}").unwrap();
            z.finish().unwrap();
        }
        assert!(install(d.path(), &p).is_err());
        assert!(!location(d.path()).exists());
    }
    #[test]
    #[ignore = "Explicit qa archive install only; preserves isolated installation evidence"]
    fn real_archive_install() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let qa = if base.ends_with("core-harness") {
            base.join("../../../qa")
        } else {
            base.join("../qa")
        }
        .canonicalize()
        .unwrap();
        let dest = qa.join(format!("visual-retrieval/install-{}", id()));
        fs::create_dir(&dest).unwrap();
        let source = qa.join("visual-encoder/tagrove-clip-v01-windows-x64.sqclippack");
        assert_eq!(install(&dest, &source).unwrap()["installed"], true);
        assert_eq!(status(&dest)["verified"], false);
        let p = location(&dest).join("config.json");
        let original = fs::read(&p).unwrap();
        fs::write(&p, b"tampered").unwrap();
        assert!(verify(&dest).is_err());
        fs::write(&p, original).unwrap();
        assert_eq!(install(&dest, &source).unwrap()["alreadyInstalled"], true);
        println!("isolated installation: {}", dest.display());
    }
}

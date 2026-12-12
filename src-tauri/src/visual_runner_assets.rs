//! Windows read-handle ownership for session assets.
use crate::model::*;
use std::path::Path;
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

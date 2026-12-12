//! Installed pinned assets only; no QA discovery or caller-supplied entry path.
use crate::{
    model::*, visual_host, visual_runner_assets as assets, visual_runner_contract as contract,
    visual_runner_control::Controller, visual_runner_install, visual_runner_protocol,
    visual_runner_session::Session,
};
use serde_json::Value;
use std::{
    path::Path,
    time::{Duration, Instant},
};
pub(crate) fn prepare(root: &Path) -> Result<Controller> {
    if !contract::ENABLED {
        return Err(err("VISUAL_DISABLED", "执行资格未启用"));
    }
    for path in [
        root.join("capabilities"),
        root.join("capabilities/visual"),
        crate::visual_capability::location(root),
        root.join("capabilities/text-runner"),
        visual_runner_install::location(root),
    ] {
        let meta = std::fs::symlink_metadata(&path).map_err(|e| err("VISUAL_CAPABILITY", e))?;
        if !meta.is_dir() || crate::fsops::is_link(&meta) {
            return Err(err("VISUAL_CAPABILITY", "已安装能力路径不可为链接"));
        }
    }
    let base = crate::visual_capability::location(root)
        .canonicalize()
        .map_err(|e| err("VISUAL_CAPABILITY", e))?;
    let bundle = visual_runner_install::location(root)
        .canonicalize()
        .map_err(|e| err("VISUAL_CAPABILITY", e))?;
    contract::verify_staged(contract::ID, &bundle, &|| true)?;
    // Initial enable validates the base. Startup repeats verification under held handles.
    visual_host::verify(&base, &|| true)?;
    Ok(Controller::new_budgeted(
        move |serial, current, deadline| {
            let check = || -> Result<()> {
                if Instant::now() >= deadline {
                    return Err(err("VISUAL_TIMEOUT", "启动预算耗尽"));
                }
                if !current() {
                    return Err(err("VISUAL_CANCELLED", "启动取消"));
                }
                Ok(())
            };
            check()?;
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
            let mut files = assets::hold_assets(&base, &names)?;
            let names = [
                "runner.manifest.json",
                "manifest.draft.json",
                "runner/contract.py",
                "runner/core.py",
                "runner/entry.py",
                "runner/read_guard.py",
            ]
            .map(str::to_owned);
            files.extend(assets::hold_assets(&bundle, &names)?);
            contract::verify_staged(contract::ID, &bundle, &|| {
                current() && Instant::now() < deadline
            })?;
            visual_host::verify(&base, &|| current() && Instant::now() < deadline)?;
            check()?;
            let normal = |p: &Path| {
                std::path::PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))
            };
            let cap = normal(&base);
            let runner = normal(&bundle);
            Ok(Box::new(Session::launch_current(
                &cap,
                &runner.join("runner/entry.py"),
                &[
                    cap.as_os_str(),
                    std::ffi::OsStr::new(visual_runner_protocol::EXECUTION),
                ],
                serial as i64,
                files,
                deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_secs(30)),
                Duration::from_secs(60),
                &|| current(),
            )?))
        },
    ))
}

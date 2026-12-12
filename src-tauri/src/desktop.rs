//! Global palette shortcut and a tray-backed background lifetime.
use crate::{floating, model::*, AppState};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use tauri::{Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

pub const DEFAULT_SHORTCUT: &str = "Ctrl+Alt+T";
struct ShortcutConfig {
    configured: String,
    active: Option<Shortcut>,
    error: String,
}
pub struct Desktop {
    shortcut: Mutex<ShortcutConfig>,
    tray_ready: AtomicBool,
}

fn parse(value: &str) -> Result<Option<Shortcut>> {
    if value.is_empty() {
        return Ok(None);
    }
    let parts: Vec<_> = value.split('+').collect();
    let key = parts.last().copied().unwrap_or("");
    let valid_key = (key.len() == 1
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()))
        || key
            .strip_prefix('F')
            .and_then(|v| v.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n));
    let mods = &parts[..parts.len() - 1];
    if !valid_key
        || mods.is_empty()
        || !mods.iter().any(|m| matches!(*m, "Ctrl" | "Alt"))
        || mods.iter().any(|m| !matches!(*m, "Ctrl" | "Alt" | "Shift"))
        || mods.iter().enumerate().any(|(i, m)| mods[..i].contains(m))
        || (key == "F4" && mods.contains(&"Alt"))
    {
        return Err(err(
            "INVALID_INPUT",
            "请使用 Ctrl 或 Alt 加字母、数字或功能键，避免系统保留快捷键",
        ));
    }
    value
        .parse::<Shortcut>()
        .map(Some)
        .map_err(|_| err("INVALID_INPUT", "快捷键格式无效"))
}

pub fn status(app: &tauri::AppHandle) -> Result<Value> {
    let desktop = app.state::<Desktop>();
    let config = desktop
        .shortcut
        .lock()
        .map_err(|_| err("INTERNAL_ERROR", "快捷键状态锁异常"))?;
    let settings = app.state::<AppState>().store()?.bootstrap()?["settings"].clone();
    let close_action = settings["closeAction"]
        .as_str()
        .filter(|v| matches!(*v, "background" | "exit"))
        .unwrap_or("ask");
    Ok(
        json!({"closeAction":close_action,"shortcut":config.configured,"registered":config.active.is_some(),"error":config.error,"backgroundAvailable":desktop.tray_ready.load(Ordering::SeqCst)}),
    )
}

pub fn save_shortcut(app: &tauri::AppHandle, state: &AppState, value: &str) -> Result<Value> {
    let next = parse(value)?;
    let desktop = app.state::<Desktop>();
    let mut config = desktop
        .shortcut
        .lock()
        .map_err(|_| err("INTERNAL_ERROR", "快捷键状态锁异常"))?;
    if config.active == next && (next.is_some() || config.configured.is_empty()) {
        return Ok(json!({"shortcut":config.configured}));
    }
    // Register first: an occupied replacement must leave the working shortcut intact.
    if let Some(next) = next {
        app.global_shortcut()
            .register(next)
            .map_err(|_| err("SHORTCUT_CONFLICT", "快捷键已被占用，请换一组组合键"))?;
    }
    if let Some(old) = config.active {
        if let Err(e) = app.global_shortcut().unregister(old) {
            if let Some(next) = next {
                let _ = app.global_shortcut().unregister(next);
            }
            return Err(err("SHORTCUT_ERROR", e));
        }
    }
    let saved = state.store().and_then(|s|s.conn.execute("INSERT INTO settings(key,value) VALUES('floatingShortcut',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[json!(value).to_string()]).map(|_|()).map_err(sql_err));
    if let Err(e) = saved {
        if let Some(next) = next {
            let _ = app.global_shortcut().unregister(next);
        }
        if let Some(old) = config.active {
            let _ = app.global_shortcut().register(old);
        }
        return Err(e);
    }
    config.configured = value.to_owned();
    config.active = next;
    config.error.clear();
    Ok(json!({"shortcut":value}))
}

pub fn background(app: &tauri::AppHandle) -> Result<Value> {
    if !app.state::<Desktop>().tray_ready.load(Ordering::SeqCst) {
        return Err(err("TRAY_UNAVAILABLE", "系统托盘不可用，请保持窗口打开"));
    }
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|e| err("WINDOW_ERROR", e))?;
    }
    Ok(json_ok())
}

pub fn setup(app: &tauri::AppHandle, state: &AppState) -> Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    };
    let settings = state.store()?.bootstrap()?["settings"].clone();
    let english = settings["language"] == "en";
    let configured = settings["floatingShortcut"]
        .as_str()
        .unwrap_or(DEFAULT_SHORTCUT)
        .to_owned();
    app.manage(Desktop {
        shortcut: Mutex::new(ShortcutConfig {
            configured: configured.clone(),
            active: None,
            error: String::new(),
        }),
        tray_ready: AtomicBool::new(false),
    });
    let main = MenuItem::with_id(
        app,
        "desktop-main",
        if english {
            "Open Tagrove"
        } else {
            "打开拾签"
        },
        true,
        None::<&str>,
    )
    .map_err(|e| err("TRAY_ERROR", e))?;
    let palette = MenuItem::with_id(
        app,
        "desktop-palette",
        if english {
            "Open tag palette"
        } else {
            "打开标签浮窗"
        },
        true,
        None::<&str>,
    )
    .map_err(|e| err("TRAY_ERROR", e))?;
    let exit = MenuItem::with_id(
        app,
        "desktop-exit",
        if english { "Quit" } else { "退出软件" },
        true,
        None::<&str>,
    )
    .map_err(|e| err("TRAY_ERROR", e))?;
    let menu =
        Menu::with_items(app, &[&main, &palette, &exit]).map_err(|e| err("TRAY_ERROR", e))?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| err("TRAY_ERROR", "程序图标不可用"))?;
    TrayIconBuilder::with_id("desktop-tray")
        .icon(icon)
        .tooltip(if english { "Tagrove" } else { "拾签" })
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "desktop-main" => {
                let _ = floating::main_show(app);
            }
            "desktop-palette" => {
                let state = app.state::<AppState>();
                if let Err(e) = floating::open(app, &state) {
                    let _ = app.emit("desktop-error", e);
                }
            }
            "desktop-exit" => {
                let _ = floating::main_show(app);
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.emit("desktop-exit-requested", ());
                }
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                let _ = floating::main_show(tray.app_handle());
            }
        })
        .build(app)
        .map_err(|e| err("TRAY_ERROR", e))?;
    app.state::<Desktop>()
        .tray_ready
        .store(true, Ordering::SeqCst);
    let registered = parse(&configured).and_then(|shortcut| {
        if let Some(shortcut) = shortcut {
            app.global_shortcut()
                .register(shortcut)
                .map_err(|_| err("SHORTCUT_CONFLICT", "快捷键已被占用，请在偏好设置中修改"))?;
        }
        Ok(shortcut)
    });
    let desktop = app.state::<Desktop>();
    let mut config = desktop
        .shortcut
        .lock()
        .map_err(|_| err("INTERNAL_ERROR", "快捷键状态锁异常"))?;
    match registered {
        Ok(shortcut) => config.active = shortcut,
        Err(e) => config.error = e,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_custom_shortcuts_and_disable() {
        for value in ["Ctrl+Alt+T", "Ctrl+Shift+F12", "Alt+9", ""] {
            assert!(parse(value).is_ok(), "{value}");
        }
        for value in [
            "T",
            "Shift+T",
            "Alt+F4",
            "Ctrl+Ctrl+T",
            "Ctrl+",
            "Ctrl+Escape",
            "Ctrl+F25",
            "Meta+T",
        ] {
            assert!(parse(value).is_err(), "{value}");
        }
    }
}

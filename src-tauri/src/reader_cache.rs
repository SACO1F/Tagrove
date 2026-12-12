//! Process-local reader payloads. Every caller refreshes source identity before lookup.
use crate::{db::Store, fsops, model::*, office, text_document};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, Weak,
    },
};

const BUDGET: usize = 48 * 1024 * 1024;
const ENTRY_LIMIT: usize = 24;
const ENTRY_BUDGET: usize = 12 * 1024 * 1024;
#[derive(Default)]
pub struct ReaderCache {
    state: Mutex<State>,
    preloading: AtomicBool,
}
#[derive(Default)]
struct State {
    entries: HashMap<String, Entry>,
    flights: HashMap<String, Weak<Mutex<()>>>,
    bytes: usize,
    clock: u64,
    generation: u64,
    hits: u64,
    loads: u64,
}
struct Entry {
    value: Value,
    bytes: usize,
    touched: u64,
}
fn weight(value: &Value) -> usize {
    std::mem::size_of::<Value>()
        + match value {
            Value::String(s) => s.len(),
            Value::Array(a) => a.iter().map(weight).sum(),
            Value::Object(o) => o.iter().map(|(k, v)| k.len() + 32 + weight(v)).sum(),
            _ => 0,
        }
}
impl ReaderCache {
    pub fn preload(&self, root: &Path, f: &FileRecord) -> Result<Value> {
        let Some(action) = preload_action(f) else {
            return Ok(json!({"ready":false,"reason":"unsupported-or-budget"}));
        };
        if self
            .preloading
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(json!({"ready":false,"reason":"busy"}));
        }
        struct Permit<'a>(&'a AtomicBool);
        impl Drop for Permit<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _permit = Permit(&self.preloading);
        if action == "preview" {
            let dimensions = image::ImageReader::open(&f.path)
                .ok()
                .and_then(|r| r.with_guessed_format().ok())
                .and_then(|r| r.into_dimensions().ok());
            if !dimensions.is_some_and(|(w, h)| u64::from(w) * u64::from(h) <= 16_000_000) {
                return Ok(json!({"ready":false,"reason":"image-dimensions"}));
            }
        }
        self.read(root, f, action, &json!({"large":true,"sheet":0}))?;
        Ok(json!({"ready":true,"action":action}))
    }
    pub fn clear(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.entries.clear();
            s.bytes = 0;
            s.generation += 1;
        }
    }
    pub fn status(&self) -> Result<Value> {
        let s = self
            .state
            .lock()
            .map_err(|_| err("INTERNAL_ERROR", "预览缓存锁异常"))?;
        Ok(
            json!({"entries":s.entries.len(),"bytes":s.bytes,"budget":BUDGET,"hits":s.hits,"loads":s.loads}),
        )
    }
    fn get_or_load(&self, key: String, load: impl FnOnce() -> Result<Value>) -> Result<Value> {
        let flight = {
            let mut s = self
                .state
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "预览缓存锁异常"))?;
            s.flights.retain(|_, v| v.strong_count() > 0);
            if let Some(f) = s.flights.get(&key).and_then(Weak::upgrade) {
                f
            } else {
                let f = Arc::new(Mutex::new(()));
                s.flights.insert(key.clone(), Arc::downgrade(&f));
                f
            }
        };
        // Only the same payload waits; unrelated foreground reads never hold this lock.
        let _guard = flight
            .lock()
            .map_err(|_| err("INTERNAL_ERROR", "预览读取锁异常"))?;
        let generation = {
            let mut s = self
                .state
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "预览缓存锁异常"))?;
            s.clock += 1;
            let tick = s.clock;
            if let Some(entry) = s.entries.get_mut(&key) {
                entry.touched = tick;
                let value = entry.value.clone();
                s.hits += 1;
                return Ok(value);
            }
            s.loads += 1;
            s.generation
        };
        let value = load()?;
        let bytes = key.len() + weight(&value);
        if bytes <= ENTRY_BUDGET {
            let mut s = self
                .state
                .lock()
                .map_err(|_| err("INTERNAL_ERROR", "预览缓存锁异常"))?;
            if generation == s.generation {
                while s.bytes + bytes > BUDGET || s.entries.len() >= ENTRY_LIMIT {
                    let Some(old) = s
                        .entries
                        .iter()
                        .min_by_key(|(_, e)| e.touched)
                        .map(|(k, _)| k.clone())
                    else {
                        break;
                    };
                    if let Some(entry) = s.entries.remove(&old) {
                        s.bytes -= entry.bytes;
                    }
                }
                s.clock += 1;
                let touched = s.clock;
                s.entries.insert(
                    key,
                    Entry {
                        value: value.clone(),
                        bytes,
                        touched,
                    },
                );
                s.bytes += bytes;
            }
        }
        Ok(value)
    }
    pub fn read(&self, root: &Path, f: &FileRecord, action: &str, v: &Value) -> Result<Value> {
        if f.status != "available" {
            return Err(err("FILE_UNAVAILABLE", &f.error));
        }
        let sheet = if action == "office.document" {
            v["sheet"].as_u64().unwrap_or(0)
        } else {
            0
        };
        let large = action == "preview" && v["large"].as_bool().unwrap_or(false);
        let key = json!([f.id, f.path, f.revision, f.identity, action, sheet, large]).to_string();
        let load = || match action {
            "text.document" => text_document::read(f),
            "office.document" => office::document(f, sheet as usize),
            "office.summary" => office::summary(root, f),
            "html.document" => fsops::html_document(root, f),
            "pdf.document" => fsops::pdf_document(root, f),
            "preview" => fsops::preview(root, f, large),
            _ => Err(err("INVALID_INPUT", "不支持的阅读请求")),
        };
        // Card thumbnails already have a disk + WebView cache; retain reader payloads here.
        if action == "office.summary" || (action == "preview" && !large) {
            load()
        } else {
            self.get_or_load(key, load)
        }
    }
}
pub fn enabled(store: &Store) -> Result<bool> {
    let value: Option<String> = store
        .conn
        .query_row(
            "SELECT value FROM settings WHERE key='previewPreload'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    Ok(value.as_deref() != Some("false"))
}
/// Speculative work has stricter size/type limits than explicit reading.
pub fn preload_action(f: &FileRecord) -> Option<&'static str> {
    if f.status != "available"
        || f.bytes < 0
        || f.path.starts_with(r"\\")
        || f.path.starts_with("//")
        || f.kind == "web"
    {
        return None;
    }
    #[cfg(windows)]
    if f.path.as_bytes().get(1) == Some(&b':') {
        let drive: Vec<u16> = format!("{}\\\0", &f.path[..2]).encode_utf16().collect();
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr()) } == 4 {
            return None;
        }
    }
    let max = match f.kind.as_str() {
        "image" => 16,
        "pdf" => 8,
        _ => 4,
    } * 1024
        * 1024;
    if f.bytes > max {
        return None;
    }
    if f.kind == "image" {
        return Some("preview");
    }
    if f.kind == "pdf" {
        return Some("pdf.document");
    }
    match f.extension.to_ascii_lowercase().as_str() {
        "md" | "markdown" | "txt" | "log" if f.bytes <= 1024 * 1024 => Some("text.document"),
        "html" | "htm" if f.bytes <= 200 * 1024 => Some("html.document"),
        "docx" | "xlsx" | "pptx" | "csv" | "tsv" => Some("office.document"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source(ext: &str) -> (fsops::TmpDir, Store, FileRecord) {
        let dir = fsops::TmpDir::new();
        let path = dir.path().join(format!("test.{ext}"));
        std::fs::write(&path, "first original").unwrap();
        let mut store = Store::open(&dir.path().join("library")).unwrap();
        store
            .add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let id: String = store
            .conn
            .query_row("SELECT id FROM files LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let f = store.refresh_file(&id).unwrap();
        (dir, store, f)
    }
    #[test]
    fn cached_reader_reuses_payload_but_refresh_rejects_changed_missing_and_replaced_sources() {
        let (_dir, mut s, f) = source("txt");
        let c = ReaderCache::default();
        assert_eq!(
            c.read(&s.root, &f, "text.document", &json!({})).unwrap()["text"],
            "first original"
        );
        let refreshed = s.refresh_file(&f.id).unwrap();
        c.read(&s.root, &refreshed, "text.document", &json!({}))
            .unwrap();
        assert_eq!(c.status().unwrap()["hits"], 1);
        std::fs::write(&f.path, "second revised content, longer").unwrap();
        let current = s.refresh_file(&f.id).unwrap();
        assert_eq!(
            c.read(&s.root, &current, "text.document", &json!({}))
                .unwrap()["text"],
            "second revised content, longer"
        );
        std::fs::remove_file(&f.path).unwrap();
        let missing = s.refresh_file(&f.id).unwrap();
        assert!(c
            .read(&s.root, &missing, "text.document", &json!({}))
            .is_err());
        std::fs::write(&f.path, "replacement").unwrap();
        let replaced = s.refresh_file(&f.id).unwrap();
        if replaced.status == "available" {
            assert_ne!(replaced.identity, f.identity);
        } else {
            assert!(c
                .read(&s.root, &replaced, "text.document", &json!({}))
                .is_err());
        }
    }
    #[test]
    fn concurrent_reader_and_preload_share_one_parse() {
        let c = Arc::new(ReaderCache::default());
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let threads: Vec<_> = (0..8)
            .map(|_| {
                let c = c.clone();
                let count = count.clone();
                std::thread::spawn(move || {
                    c.get_or_load("same".into(), || {
                        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        Ok(json!({"text":"shared"}))
                    })
                    .unwrap()
                })
            })
            .collect();
        for t in threads {
            assert_eq!(t.join().unwrap()["text"], "shared");
        }
        assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
    #[test]
    fn preload_and_explicit_reader_share_the_same_payload_and_do_not_record_a_view() {
        for ext in ["txt", "html", "csv"] {
            let (_dir, s, f) = source(ext);
            let c = ReaderCache::default();
            assert_eq!(c.preload(&s.root, &f).unwrap()["ready"], true);
            let action = preload_action(&f).unwrap();
            c.read(&s.root, &f, action, &json!({})).unwrap();
            assert_eq!(c.status().unwrap()["loads"], 1);
            assert_eq!(c.status().unwrap()["hits"], 1);
            let rows: i64 = s
                .conn
                .query_row("SELECT COUNT(*) FROM reader_states", [], |r| r.get(0))
                .unwrap();
            assert_eq!(rows, 0);
            c.preloading.store(true, Ordering::SeqCst);
            assert_eq!(c.preload(&s.root, &f).unwrap()["reason"], "busy");
        }
    }
    #[test]
    fn cache_is_bounded_lru_and_clear_cannot_be_undone_by_old_work() {
        let c = ReaderCache::default();
        for n in 0..30 {
            c.get_or_load(n.to_string(), || Ok(json!({"text":"x"})))
                .unwrap();
        }
        assert_eq!(c.status().unwrap()["entries"], ENTRY_LIMIT);
        c.get_or_load("clear".into(), || {
            c.clear();
            Ok(json!({"text":"old work"}))
        })
        .unwrap();
        assert_eq!(c.status().unwrap()["entries"], 0);
        for n in 0..24 {
            c.get_or_load(format!("budget-{n}"), || {
                Ok(Value::String("x".repeat(3 * 1024 * 1024)))
            })
            .unwrap();
        }
        let status = c.status().unwrap();
        assert!(status["bytes"].as_u64().unwrap() <= BUDGET as u64);
        assert!(status["entries"].as_u64().unwrap() < 24);
        c.clear();
        c.get_or_load("oversized".into(), || {
            Ok(Value::String("x".repeat(ENTRY_BUDGET + 1)))
        })
        .unwrap();
        assert_eq!(c.status().unwrap()["entries"], 0);
    }
    #[test]
    fn failures_are_not_cached_and_sheet_keys_are_distinct() {
        let c = ReaderCache::default();
        assert!(c
            .get_or_load("retry".into(), || Err(err("FILE_CHANGED", "changed")))
            .is_err());
        assert_eq!(
            c.get_or_load("retry".into(), || Ok(json!("fresh")))
                .unwrap(),
            "fresh"
        );
        let (_dir, s, f) = source("csv");
        assert!(c
            .read(&s.root, &f, "office.document", &json!({"sheet":0}))
            .is_ok());
        // A payload for another sheet must go through the parser, even when invalid.
        let before = c.status().unwrap()["loads"].as_u64().unwrap();
        let _ = c.read(&s.root, &f, "office.document", &json!({"sheet":1}));
        assert_eq!(c.status().unwrap()["loads"], before + 1);
    }
    #[test]
    fn speculation_skips_unavailable_network_oversized_and_external_engines() {
        let (_dir, mut s, mut f) = source("txt");
        assert!(enabled(&s).unwrap());
        s.save_settings(&json!({"key":"previewPreload","value":false}))
            .unwrap();
        assert!(!enabled(&s).unwrap());
        assert!(s
            .save_settings(&json!({"key":"previewPreload","value":"yes"}))
            .is_err());
        assert_eq!(preload_action(&f), Some("text.document"));
        f.bytes = 2 * 1024 * 1024;
        assert_eq!(preload_action(&f), None);
        f.bytes = 12;
        f.path = r"\\server\share\test.txt".into();
        assert_eq!(preload_action(&f), None);
        f.path = "C:/test.doc".into();
        f.extension = "doc".into();
        assert_eq!(preload_action(&f), None);
        f.extension = "txt".into();
        f.status = "missing".into();
        assert_eq!(preload_action(&f), None);
    }
}

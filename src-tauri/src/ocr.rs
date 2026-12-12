//! Optional approved offline capability. Source files, annotations and main schema are untouched.
use crate::{
    db::Store,
    fsops,
    model::*,
    worker_protocol::{self, Request},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
const APPROVED: &str = include_str!("../vision-pack.sha256");
#[path = "ocr_pdf.rs"]
pub mod pdf;
#[path = "ocr_text.rs"]
mod text;
pub use text::{attach, document, project_pending, resolve, snippet, VALID_DOC_SQL};
const MAX_BYTES: u64 = 768 * 1024 * 1024;
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Asset {
    path: String,
    bytes: u64,
    sha256: String,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    protocol: u32,
    id: String,
    platform: String,
    engine: String,
    python: String,
    worker: String,
    files: Vec<Asset>,
}
fn approved(bytes: &[u8]) -> Result<Manifest> {
    if bytes.len() > 2 * 1024 * 1024 || hash(bytes) != APPROVED.trim() {
        return Err(err("OCR_PACK_INVALID", "能力包与当前程序批准的指纹不符"));
    }
    let m: Manifest = serde_json::from_slice(bytes).map_err(|e| err("OCR_PACK_INVALID", e))?;
    if m.format != 1
        || m.protocol != 1
        || m.id != "tagrove-ocr-windows-x64-v1"
        || m.platform != "windows-x64"
        || m.python != "runtime/python.exe"
        || m.worker != "worker.py"
        || m.files.len() > 10000
    {
        return Err(err("OCR_PACK_INVALID", "能力包协议不兼容"));
    }
    let mut names = HashSet::new();
    let mut total = 0u64;
    for f in &m.files {
        if f.path.split('/').any(|part| {
            part.is_empty() || part == ".." || part == "." || part.contains(['\\', ':'])
        }) || !names.insert(f.path.to_lowercase())
            || f.bytes > 128 * 1024 * 1024
            || f.sha256.len() != 64
        {
            return Err(err("OCR_PACK_INVALID", "能力包路径或大小无效"));
        }
        total = total
            .checked_add(f.bytes)
            .ok_or_else(|| err("OCR_PACK_INVALID", "能力包大小溢出"))?;
    }
    if total > MAX_BYTES {
        return Err(err("OCR_PACK_INVALID", "能力包超过展开上限"));
    }
    Ok(m)
}
fn safe_dir(path: &Path) -> Result<()> {
    if path.exists() {
        let meta = fs::symlink_metadata(path).map_err(|e| err("OCR_STORAGE", e))?;
        if fsops::is_link(&meta) || !meta.is_dir() {
            return Err(err("OCR_STORAGE", "能力或缓存目录不可为链接"));
        }
    } else {
        fs::create_dir(path).map_err(|e| err("OCR_STORAGE", e))?;
    }
    Ok(())
}
fn cap_path(root: &Path) -> PathBuf {
    root.join("capabilities").join(APPROVED.trim())
}
fn verify(root: &Path) -> Result<Manifest> {
    verify_checked(root, || true)
}
fn verify_checked(root: &Path, current: impl Fn() -> bool) -> Result<Manifest> {
    if !current() {
        return Err(err("OCR_CANCELLED", "任务已取消"));
    }
    let parent = root.join("capabilities");
    safe_dir(&parent)?;
    let cap = cap_path(root);
    if !cap.exists() {
        return Err(err("OCR_NOT_INSTALLED", "请先安装匹配的离线 OCR 能力包"));
    }
    safe_dir(&cap)?;
    let meta =
        fs::symlink_metadata(cap.join("manifest.json")).map_err(|e| err("OCR_PACK_INVALID", e))?;
    if fsops::is_link(&meta) || meta.len() > 2 * 1024 * 1024 {
        return Err(err("OCR_PACK_INVALID", "能力包清单无效"));
    }
    let bytes = fs::read(cap.join("manifest.json")).map_err(|e| err("OCR_PACK_INVALID", e))?;
    let m = approved(&bytes)?;
    let expected: HashSet<_> = m
        .files
        .iter()
        .map(|f| f.path.as_str())
        .chain(std::iter::once("manifest.json"))
        .collect();
    let mut pending = vec![cap.clone()];
    let mut count = 0;
    while let Some(dir) = pending.pop() {
        for item in fs::read_dir(dir).map_err(|e| err("OCR_PACK_INVALID", e))? {
            let item = item.map_err(|e| err("OCR_PACK_INVALID", e))?;
            count += 1;
            if count % 32 == 0 && !current() {
                return Err(err("OCR_CANCELLED", "任务已取消"));
            }
            if count > 15000 {
                return Err(err("OCR_PACK_INVALID", "能力目录条目超限"));
            }
            let meta = fs::symlink_metadata(item.path()).map_err(|e| err("OCR_PACK_INVALID", e))?;
            if fsops::is_link(&meta) {
                return Err(err("OCR_PACK_INVALID", "能力目录不可包含链接"));
            }
            if meta.is_dir() {
                pending.push(item.path());
            } else if !meta.is_file()
                || !expected.contains(
                    item.path()
                        .strip_prefix(&cap)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                        .as_str(),
                )
            {
                return Err(err("OCR_PACK_INVALID", "能力目录含未批准文件"));
            }
        }
    }
    for (index, f) in m.files.iter().enumerate() {
        if index % 32 == 0 && !current() {
            return Err(err("OCR_CANCELLED", "任务已取消"));
        }
        let p = cap.join(&f.path);
        let mut cursor = p.parent();
        while let Some(d) = cursor {
            if !d.starts_with(&cap) {
                break;
            }
            safe_dir(d)?;
            cursor = d.parent();
        }
        let meta = fs::symlink_metadata(&p).map_err(|e| err("OCR_PACK_INVALID", e))?;
        if fsops::is_link(&meta) || !meta.is_file() || meta.len() != f.bytes {
            return Err(err("OCR_PACK_INVALID", "能力包文件缺失或变化"));
        }
        let mut file = File::open(p).map_err(|e| err("OCR_PACK_INVALID", e))?;
        let mut hasher = Sha256::new();
        std::io::copy(&mut file, &mut hasher).map_err(|e| err("OCR_PACK_INVALID", e))?;
        if format!("{:x}", hasher.finalize()) != f.sha256 {
            return Err(err("OCR_PACK_INVALID", "能力包校验失败，请重新安装"));
        }
    }
    Ok(m)
}
pub fn install(root: &Path, path: &Path) -> Result<Value> {
    if cfg!(not(all(windows, target_arch = "x86_64"))) {
        return Err(err("OCR_PLATFORM", "当前能力包仅支持 Windows x64"));
    }
    let mut archive =
        zip::ZipArchive::new(File::open(path).map_err(|e| err("OCR_PACK_INVALID", e))?)
            .map_err(|e| err("OCR_PACK_INVALID", e))?;
    let mut bytes = vec![];
    archive
        .by_name("manifest.json")
        .map_err(|e| err("OCR_PACK_INVALID", e))?
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| err("OCR_PACK_INVALID", e))?;
    let m = approved(&bytes)?;
    if archive.len() != m.files.len() + 1 {
        return Err(err("OCR_PACK_INVALID", "能力包条目数量不符"));
    }
    let expected: HashSet<_> = m
        .files
        .iter()
        .map(|f| f.path.as_str())
        .chain(std::iter::once("manifest.json"))
        .collect();
    let mut seen = HashSet::new();
    for i in 0..archive.len() {
        let f = archive
            .by_index(i)
            .map_err(|e| err("OCR_PACK_INVALID", e))?;
        let name = f.name().map_err(|e| err("OCR_PACK_INVALID", e))?.into_owned();
        if !expected.contains(name.as_str())
            || !seen.insert(name.clone())
            || f.is_dir()
            || f.unix_mode().is_some_and(|v| v & 0o170000 == 0o120000)
        {
            return Err(err("OCR_PACK_INVALID", "能力包包含额外、重复或链接条目"));
        }
    }
    let parent = root.join("capabilities");
    safe_dir(&parent)?;
    let target = cap_path(root);
    if target.exists() {
        safe_dir(&target)?;
        if verify(root).is_ok() {
            return Ok(json!({"installed":true,"engine":m.engine,"alreadyInstalled":true}));
        }
    }
    let temp = tempfile::Builder::new()
        .prefix("install-")
        .tempdir_in(&parent)
        .map_err(|e| err("OCR_STORAGE", e))?;
    for f in &m.files {
        let mut item = archive
            .by_name(&f.path)
            .map_err(|e| err("OCR_PACK_INVALID", e))?;
        if item.size() != f.bytes {
            return Err(err("OCR_PACK_INVALID", "能力包条目长度不符"));
        }
        let p = temp.path().join(&f.path);
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| err("OCR_STORAGE", e))?;
        let mut output = File::options()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|e| err("OCR_STORAGE", e))?;
        let mut h = Sha256::new();
        let mut remaining = f.bytes;
        let mut b = [0u8; 65536];
        loop {
            let n = item.read(&mut b).map_err(|e| err("OCR_PACK_INVALID", e))?;
            if n == 0 {
                break;
            }
            remaining = remaining
                .checked_sub(n as u64)
                .ok_or_else(|| err("OCR_PACK_INVALID", "能力包解压超限"))?;
            h.update(&b[..n]);
            output
                .write_all(&b[..n])
                .map_err(|e| err("OCR_STORAGE", e))?;
        }
        if remaining != 0 || format!("{:x}", h.finalize()) != f.sha256 {
            return Err(err("OCR_PACK_INVALID", "能力包条目校验失败"));
        }
        output.flush().map_err(|e| err("OCR_STORAGE", e))?;
    }
    fs::write(temp.path().join("manifest.json"), &bytes).map_err(|e| err("OCR_STORAGE", e))?;
    File::options()
        .write(true)
        .open(temp.path().join("manifest.json"))
        .and_then(|file| file.sync_all())
        .map_err(|e| err("OCR_STORAGE", e))?;
    let repaired = target.exists();
    if repaired {
        // Keep the complete previous directory for inspection; never recursively delete it.
        let checked_parent = parent.canonicalize().map_err(|e| err("OCR_STORAGE", e))?;
        let checked_target = target.canonicalize().map_err(|e| err("OCR_STORAGE", e))?;
        if checked_target.parent() != Some(checked_parent.as_path()) {
            return Err(err("OCR_STORAGE", "能力目录超出预期位置"));
        }
        fs::rename(
            &target,
            parent.join(format!("{}.replaced-{}", APPROVED.trim(), id())),
        )
        .map_err(|e| err("OCR_STORAGE", e))?;
    }
    fs::rename(temp.path(), &target).map_err(|e| err("OCR_STORAGE", e))?;
    Ok(
        json!({"installed":true,"repaired":repaired,"engine":m.engine,"bytes":m.files.iter().map(|f|f.bytes).sum::<u64>()}),
    )
}
fn database(root: &Path) -> Result<Connection> {
    safe_dir(&root.join("cache"))?;
    safe_dir(&root.join("cache/ocr"))?;
    let db = root.join("cache/ocr/tasks.sqlite");
    if db.exists() && fsops::is_link(&fs::symlink_metadata(&db).map_err(|e| err("OCR_STORAGE", e))?)
    {
        return Err(err("OCR_STORAGE", "任务缓存不可为链接"));
    }
    let c = Connection::open(db).map_err(sql_err)?;
    c.busy_timeout(Duration::from_secs(3)).map_err(sql_err)?;
    c.execute_batch("PRAGMA journal_mode=WAL;PRAGMA secure_delete=ON;CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY,value TEXT NOT NULL);CREATE TABLE IF NOT EXISTS control(id INTEGER PRIMARY KEY CHECK(id=1),generation INTEGER NOT NULL DEFAULT 0,enabled INTEGER NOT NULL DEFAULT 0);INSERT OR IGNORE INTO control(id) VALUES(1);CREATE TABLE IF NOT EXISTS jobs(id TEXT PRIMARY KEY,file_id TEXT NOT NULL UNIQUE,revision TEXT NOT NULL,identity TEXT NOT NULL,generation INTEGER NOT NULL,state TEXT NOT NULL,error TEXT NOT NULL DEFAULT '',output TEXT NOT NULL DEFAULT '',created INTEGER NOT NULL,updated INTEGER NOT NULL);").map_err(sql_err)?;
    c.execute_batch("CREATE TABLE IF NOT EXISTS task_history(job_id TEXT NOT NULL,generation INTEGER NOT NULL,file_id TEXT NOT NULL,state TEXT NOT NULL,error TEXT NOT NULL,created INTEGER NOT NULL,updated INTEGER NOT NULL,PRIMARY KEY(job_id,generation));
CREATE TRIGGER IF NOT EXISTS ocr_history_insert AFTER INSERT ON jobs BEGIN INSERT INTO task_history VALUES(NEW.id,NEW.generation,NEW.file_id,NEW.state,NEW.error,NEW.created,NEW.updated) ON CONFLICT(job_id,generation) DO UPDATE SET state=excluded.state,error=excluded.error,updated=excluded.updated; DELETE FROM task_history WHERE rowid NOT IN(SELECT rowid FROM task_history ORDER BY updated DESC,rowid DESC LIMIT 1000); END;
CREATE TRIGGER IF NOT EXISTS ocr_history_update AFTER UPDATE ON jobs BEGIN INSERT INTO task_history VALUES(NEW.id,NEW.generation,NEW.file_id,NEW.state,NEW.error,NEW.created,NEW.updated) ON CONFLICT(job_id,generation) DO UPDATE SET state=excluded.state,error=excluded.error,updated=excluded.updated; DELETE FROM task_history WHERE rowid NOT IN(SELECT rowid FROM task_history ORDER BY updated DESC,rowid DESC LIMIT 1000); END;
INSERT OR IGNORE INTO task_history SELECT id,generation,file_id,state,error,created,updated FROM jobs WHERE NOT EXISTS(SELECT 1 FROM meta WHERE key='historySeeded') ORDER BY updated DESC LIMIT 1000; INSERT OR IGNORE INTO meta VALUES('historySeeded','1');").map_err(sql_err)?;
    pdf::schema(&c)?;
    let fingerprint: Option<String> = c
        .query_row(
            "SELECT value FROM meta WHERE key='capabilityFingerprint'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let projection: Option<String> = c
        .query_row("SELECT value FROM meta WHERE key='projection'", [], |r| {
            r.get(0)
        })
        .optional()
        .map_err(sql_err)?;
    if fingerprint.as_deref() != Some(APPROVED.trim()) || projection.as_deref() != Some("2") {
        let tx = c.unchecked_transaction().map_err(sql_err)?;
        tx.execute("UPDATE control SET enabled=0,generation=generation+1", [])
            .map_err(sql_err)?;
        tx.execute("UPDATE jobs SET state='interrupted',generation=generation+1,output='',error='OCR 能力版本已变化，请重试',updated=? WHERE state!='cancelled'",[now()]).map_err(sql_err)?;
        tx.execute("INSERT INTO meta(key,value) VALUES('capabilityFingerprint',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[APPROVED.trim()]).map_err(sql_err)?;
        tx.execute("INSERT INTO meta(key,value) VALUES('projection','2') ON CONFLICT(key) DO UPDATE SET value=excluded.value",[]).map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
    }
    Ok(c)
}
pub fn recover(root: &Path) -> Result<()> {
    let c = match database(root) {
        Ok(c) => c,
        Err(e) if e.contains("not a database") || e.contains("malformed") => {
            let folder = root.join("cache/ocr");
            safe_dir(&folder)?;
            let suffix = id();
            for name in ["tasks.sqlite", "tasks.sqlite-wal", "tasks.sqlite-shm"] {
                let file = folder.join(name);
                if file.exists() {
                    let meta = fs::symlink_metadata(&file).map_err(|e| err("OCR_STORAGE", e))?;
                    if !meta.is_file() || fsops::is_link(&meta) {
                        return Err(err("OCR_STORAGE", "损坏的任务缓存不可为链接"));
                    }
                    fs::rename(&file, folder.join(format!("{name}.corrupt-{suffix}")))
                        .map_err(|e| err("OCR_STORAGE", e))?;
                }
            }
            database(root)?
        }
        Err(e) => return Err(e),
    };
    c.execute_batch("BEGIN IMMEDIATE;UPDATE control SET enabled=0,generation=generation+1;UPDATE jobs SET state=CASE state WHEN 'running' THEN 'interrupted' ELSE 'paused' END,updated=strftime('%s','now')*1000 WHERE state IN ('running','queued');COMMIT;").map_err(sql_err)
}
pub fn status(root: &Path) -> Result<Value> {
    let c = database(root)?;
    let enabled: bool = c
        .query_row("SELECT enabled FROM control", [], |r| r.get(0))
        .map_err(sql_err)?;
    let mut q=c.prepare("SELECT id,file_id,state,error,created,updated FROM jobs ORDER BY updated DESC,id LIMIT 50").map_err(sql_err)?;
    let rows=q.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"fileId":r.get::<_,String>(1)?,"state":r.get::<_,String>(2)?,"error":r.get::<_,String>(3)?,"createdAt":r.get::<_,i64>(4)?,"updatedAt":r.get::<_,i64>(5)?}))).map_err(sql_err)?.collect::<std::result::Result<Vec<_>,_>>().map_err(sql_err)?;
    let total: i64 = c
        .query_row("SELECT count(*) FROM jobs", [], |r| r.get(0))
        .map_err(sql_err)?;
    let mut counts = serde_json::Map::new();
    let mut st = c
        .prepare("SELECT state,count(*) FROM jobs GROUP BY state")
        .map_err(sql_err)?;
    for row in st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(sql_err)?
    {
        let (state, n) = row.map_err(sql_err)?;
        counts.insert(state, json!(n));
    }
    let projection_error: String = c
        .query_row(
            "SELECT value FROM meta WHERE key='projectionError'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .unwrap_or_default();
    let installed = cap_path(root).join("manifest.json").is_file();
    Ok(
        json!({"userEnabled":allowed(root)?,"projectionError":projection_error,"counts":counts,"installed":installed,"enabled":enabled,"jobs":rows,"total":total,"protocol":1,"engine":"rapidocr-3.10.0-ppocrv6-small-ort1.31.0","packageFingerprint":APPROVED.trim()}),
    )
}
/// Read-only inventory and the most recent probe outcome. Does not run a test.
pub fn diagnostics(root: &Path) -> Result<Value> {
    let c = database(root)?;
    let probe: Option<Value> = c.query_row(
        "SELECT id,state,error,updated,output FROM jobs WHERE file_id='@probe' ORDER BY updated DESC,id DESC LIMIT 1",
        [], |r| {
            let output: String = r.get(4)?;
            let result = serde_json::from_str::<Value>(&output).unwrap_or(Value::Null);
            Ok(json!({"id":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,
                "error":r.get::<_,String>(2)?,"updatedAt":r.get::<_,i64>(3)?,"result":result}))
        }).optional().map_err(sql_err)?;
    let manifest_path = cap_path(root).join("manifest.json");
    let assets = if manifest_path.is_file() {
        let meta = fs::symlink_metadata(&manifest_path).map_err(|e| err("OCR_PACK_INVALID",e))?;
        if fsops::is_link(&meta) || meta.len() > 2 * 1024 * 1024 {
            return Err(err("OCR_PACK_INVALID", "能力包清单无效"));
        }
        let bytes = fs::read(&manifest_path).map_err(|e| err("OCR_PACK_INVALID",e))?;
        approved(&bytes)?.files
    } else { vec![] };
    Ok(json!({"probe":probe,"assets":assets,"packageFingerprint":APPROVED.trim()}))
}

fn token(c: &Connection) -> Result<i64> {
    c.execute("UPDATE control SET generation=generation+1", [])
        .map_err(sql_err)?;
    c.query_row("SELECT generation FROM control", [], |r| r.get(0))
        .map_err(sql_err)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Enqueue {
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    probe: bool,
}
pub fn allowed(root: &Path) -> Result<bool> {
    let c=database(root)?;
    let value: Option<String>=c.query_row("SELECT value FROM meta WHERE key='userEnabled'",[],|r|r.get(0)).optional().map_err(sql_err)?;
    Ok(value.as_deref()!=Some("false"))
}
pub fn set_enabled(root: &Path, enabled: bool) -> Result<Value> {
    if !enabled { control(root,"pause",None)?; }
    let c=database(root)?;
    c.execute("INSERT INTO meta(key,value) VALUES('userEnabled',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[if enabled {"true"}else{"false"}]).map_err(sql_err)?;
    status(root)
}
pub fn history(s: &Store) -> Result<Value> {
    let c=database(&s.root)?;
    let mut q=c.prepare("SELECT file_id,state,error,created,updated FROM task_history ORDER BY updated DESC,rowid DESC LIMIT 100").map_err(sql_err)?;
    let rows=q.query_map([],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)?,r.get::<_,i64>(4)?))).map_err(sql_err)?;
    let mut result=vec![];
    for row in rows { let (fid,state,error,created,updated)=row.map_err(sql_err)?;
        let name=s.file_metadata(pdf::source_id(&fid).unwrap_or(&fid)).ok().map(|f|f.name).unwrap_or_else(||fid.clone());
        result.push(json!({"fileId":fid,"name":name,"page":pdf::page_number(&fid),"state":state,"error":error,"createdAt":created,"updatedAt":updated}));
    }
    Ok(json!(result))
}
pub fn enqueue(store: &Store, v: &Value) -> Result<Value> {
    if !allowed(&store.root)? {return Err(err("OCR_DISABLED","请先开启离线 OCR"));}
    if !cap_path(&store.root).join("manifest.json").is_file() {
        return Err(err("OCR_NOT_INSTALLED", "请先安装匹配的离线 OCR 能力包"));
    }
    let q: Enqueue = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    if (q.probe && !q.ids.is_empty()) || (!q.probe && (q.ids.is_empty() || q.ids.len() > 50)) {
        return Err(err("INVALID_INPUT", "每次选择 1～50 张图片或单独运行自检"));
    }
    let mut files = vec![];
    if q.probe {
        files.push(("@probe".to_owned(), "".to_owned(), "".to_owned()));
    }
    for fid in q.ids {
        let f = store.file_metadata(&fid)?;
        let live: i64 = store
            .conn
            .query_row(
                "SELECT count(*) FROM files WHERE id=? AND removed_at IS NULL",
                [&fid],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if live != 1 || f.kind != "image" || f.status != "available" {
            return Err(err("OCR_SOURCE", "仅可为可用的库内图片建立任务"));
        }
        files.push((f.id, f.revision, f.identity));
    }
    let c = database(&store.root)?;
    let tx = c.unchecked_transaction().map_err(sql_err)?;
    let count: i64 = tx
        .query_row("SELECT count(*) FROM jobs", [], |r| r.get(0))
        .map_err(sql_err)?;
    if count + files.len() as i64 > 5000 {
        return Err(err("OCR_LIMIT", "任务缓存已满，请清理后重试"));
    }
    let mut ids = vec![];
    for (fid, revision, identity) in files {
        let existing: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT id,state,revision,identity FROM jobs WHERE file_id=?",
                [&fid],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(sql_err)?;
        if let Some((id, state, rev, ident)) = &existing {
            if (["queued", "running"].contains(&state.as_str())
                || (!q.probe && state == "succeeded"))
                && rev == &revision
                && ident == &identity
            {
                ids.push(id.clone());
                continue;
            }
        }
        let jid = existing.map(|v| v.0).unwrap_or_else(id);
        let gen = token(&tx)?;
        let time = now();
        tx.execute("INSERT INTO jobs(id,file_id,revision,identity,generation,state,created,updated) VALUES(?,?,?,?,?,'queued',?,?) ON CONFLICT(file_id) DO UPDATE SET revision=excluded.revision,identity=excluded.identity,generation=excluded.generation,state='queued',error='',output='',updated=excluded.updated",params![jid,fid,revision,identity,gen,time,time]).map_err(sql_err)?;
        ids.push(jid);
    }
    tx.execute("UPDATE control SET enabled=1", [])
        .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    Ok(json!({"ids":ids}))
}
pub fn control(root: &Path, action: &str, jid: Option<&str>) -> Result<Value> {
    let c = database(root)?;
    let tx = c.unchecked_transaction().map_err(sql_err)?;
    match action {
        "pause" => {
            tx.execute("UPDATE control SET enabled=0", [])
                .map_err(sql_err)?;
            tx.execute("UPDATE jobs SET state=CASE state WHEN 'running' THEN 'interrupted' ELSE 'paused' END,generation=generation+1,updated=? WHERE state IN ('queued','running')",[now()]).map_err(sql_err)?;
        }
        "cancel" => {
            tx.execute("UPDATE jobs SET state='cancelled',generation=generation+1,output='',updated=? WHERE (? IS NULL OR id=?) AND state IN ('queued','running','paused','interrupted')",params![now(),jid,jid]).map_err(sql_err)?;
        }
        "clear" => {
            tx.execute("UPDATE control SET enabled=0,generation=generation+1", [])
                .map_err(sql_err)?;
            tx.execute("DELETE FROM pdf_pages", []).map_err(sql_err)?;
            tx.execute("DELETE FROM jobs", []).map_err(sql_err)?;
        }
        _ => return Err(err("INVALID_INPUT", "任务操作无效")),
    }
    tx.commit().map_err(sql_err)?;
    status(root)
}
#[derive(Clone)]
struct Job {
    id: String,
    fid: String,
    revision: String,
    identity: String,
    generation: i64,
}
fn current(root: &Path, job: &Job) -> bool {
    database(root).and_then(|c|c.query_row("SELECT EXISTS(SELECT 1 FROM jobs,control WHERE jobs.id=? AND jobs.generation=? AND jobs.state='running' AND control.enabled=1)",params![job.id,job.generation],|r|r.get(0)).map_err(sql_err)).unwrap_or(false)
}
fn take(root: &Path) -> Result<Option<Job>> {
    let c = database(root)?;
    let tx = c.unchecked_transaction().map_err(sql_err)?;
    let next=tx.query_row("SELECT jobs.id,file_id,revision,identity,jobs.generation FROM jobs,control WHERE control.enabled=1 AND jobs.state='queued' ORDER BY jobs.created,jobs.id LIMIT 1",[],|r|Ok(Job{id:r.get(0)?,fid:r.get(1)?,revision:r.get(2)?,identity:r.get(3)?,generation:r.get(4)?})).optional().map_err(sql_err)?;
    if let Some(j) = &next {
        tx.execute("UPDATE jobs SET state='running',updated=? WHERE id=? AND generation=? AND state='queued'",params![now(),j.id,j.generation]).map_err(sql_err)?;
    }
    tx.commit().map_err(sql_err)?;
    Ok(next)
}
fn source_current(s: &Store, j: &Job) -> bool {
    if j.fid == "@probe" {
        return true;
    }
    let fid = pdf::source_id(&j.fid).unwrap_or(&j.fid);
    s.file_metadata(fid).ok().is_some_and(|f| {
        f.status == "available"
            && f.revision == j.revision
            && f.identity == j.identity
            && s.conn
                .query_row(
                    "SELECT removed_at IS NULL FROM files WHERE id=?",
                    [fid],
                    |r| r.get::<_, bool>(0),
                )
                .unwrap_or(false)
            && fsops::inspect(Path::new(&f.path))
                .is_ok_and(|m| m.revision == j.revision && m.identity == j.identity)
    })
}
fn image(s: &Store, j: &Job) -> Result<text::Prepared> {
    use base64::Engine;
    use image::ImageDecoder;
    if !source_current(s, j) {
        return Err(err("OCR_SOURCE", "图片来源已变化"));
    }
    if pdf::source_id(&j.fid).is_some() {
        return pdf::image(s, j);
    }
    let f = s.file_metadata(&j.fid)?;
    let reader = image::ImageReader::open(&f.path)
        .map_err(|e| err("OCR_SOURCE", e))?
        .with_guessed_format()
        .map_err(|e| err("OCR_SOURCE", e))?;
    let mut decoder = reader.into_decoder().map_err(|e| err("OCR_SOURCE", e))?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > 40_000_000 {
        return Err(err("OCR_LIMIT", "图片超过 4000 万像素"));
    }
    let orientation = decoder.orientation().map_err(|e| err("OCR_SOURCE", e))?;
    let mut img = image::DynamicImage::from_decoder(decoder).map_err(|e| err("OCR_SOURCE", e))?;
    img.apply_orientation(orientation);
    let oriented = (img.width(), img.height());
    let img = if img.width() > 1600 || img.height() > 1600 {
        img.thumbnail(1600, 1600)
    } else {
        img
    }
    .to_rgb8();
    let geometry = text::Geometry {
        raw_width: w,
        raw_height: h,
        oriented_width: oriented.0,
        oriented_height: oriented.1,
        input_width: img.width(),
        input_height: img.height(),
        orientation: orientation.to_exif(),
    };
    let mut output = std::io::Cursor::new(vec![]);
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut output, image::ImageFormat::Png)
        .map_err(|e| err("OCR_SOURCE", e))?;
    if output.get_ref().len() > 8 * 1024 * 1024 {
        return Err(err("OCR_LIMIT", "缩略图超过上限"));
    }
    Ok(text::Prepared {
        png: base64::engine::general_purpose::STANDARD.encode(output.into_inner()),
        geometry,
    })
}
pub fn result(store: &Store, jid: &str) -> Result<Value> {
    let c = database(&store.root)?;
    let (job, state, output): (Job, String, String) = c
        .query_row(
            "SELECT id,file_id,revision,identity,generation,state,output FROM jobs WHERE id=?",
            [jid],
            |r| {
                Ok((
                    Job {
                        id: r.get(0)?,
                        fid: r.get(1)?,
                        revision: r.get(2)?,
                        identity: r.get(3)?,
                        generation: r.get(4)?,
                    },
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("OCR_SOURCE", "任务已清理"))?;
    if state != "succeeded" || !source_current(store, &job) {
        return Err(err("OCR_SOURCE", "任务未完成或来源已变化"));
    }
    if output.len() > worker_protocol::MAX_OUTPUT + 4096 {
        return Err(err("OCR_PROTOCOL", "任务结果超限"));
    }
    let envelope: text::Envelope =
        serde_json::from_str(&output).map_err(|e| err("OCR_PROTOCOL", e))?;
    if envelope.format != 2 {
        return Err(err("OCR_SOURCE", "OCR 缓存格式已变化，请重新识别"));
    }
    let value = serde_json::to_value(&envelope.output).map_err(|e| err("OCR_PROTOCOL", e))?;
    let request = Request {
        protocol: 1,
        id: job.id.clone(),
        generation: job.generation,
        op: if job.fid == "@probe" {
            "probe"
        } else {
            "recognize"
        }
        .into(),
        image_png: None,
    };
    let bytes = format!(
        "{}\n",
        json!({"protocol":1,"id":job.id,"generation":job.generation,"ok":true,"result":value,"error":null})
    );
    let checked = worker_protocol::parse(bytes.as_bytes(), &request)?;
    let mut value = serde_json::to_value(checked).map_err(|e| err("OCR_PROTOCOL", e))?;
    value["geometry"] = json!(envelope.geometry);
    Ok(value)
}

#[derive(Default)]
pub struct Control {
    pub installing: AtomicBool,
    pub busy: AtomicBool,
    pub stop: AtomicBool,
    pub epoch: AtomicU64,
    pub gate: Mutex<()>,
}
pub fn start(shared: Arc<Mutex<Store>>, control: Arc<Control>, notify: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        while !control.stop.load(Ordering::SeqCst) {
            if let Ok(s) = shared.lock() {
                let projection = project_pending(&s);
                if projection.as_ref().is_ok_and(|n| *n > 0) {
                    notify();
                }
                let error = projection.err().unwrap_or_default();
                if let Ok(c) = database(&s.root) {
                    let _=c.execute("INSERT INTO meta(key,value) VALUES('projectionError',?) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE meta.value!=excluded.value",[error]);
                }
            }
            let work = (|| -> Result<_> {
                let _g = control
                    .gate
                    .lock()
                    .map_err(|_| err("OCR_BUSY", "任务锁异常"))?;
                let s = shared
                    .lock()
                    .map_err(|_| err("OCR_STORAGE", "资料库不可用"))?;
                let job = take(&s.root)?;
                if job.is_some() {
                    control.busy.store(true, Ordering::SeqCst);
                }
                Ok(job.map(|j| (s.root.clone(), j, control.epoch.load(Ordering::SeqCst))))
            })();
            let Ok(Some((root, job, epoch))) = work else {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            };
            notify();
            let started = std::time::Instant::now();
            let is_current = || {
                !control.stop.load(Ordering::SeqCst)
                    && control.epoch.load(Ordering::SeqCst) == epoch
                    && current(&root, &job)
            };
            let result = (|| -> Result<_> {
                verify_checked(&root, || {
                    is_current() && started.elapsed() < Duration::from_secs(60)
                })?;
                let temp = root.join("cache/ocr/tmp");
                safe_dir(&temp)?;
                let img = if job.fid == "@probe" {
                    None
                } else {
                    let s = shared
                        .lock()
                        .map_err(|_| err("OCR_STORAGE", "资料库不可用"))?;
                    Some(image(&s, &job)?)
                };
                let req = Request {
                    protocol: 1,
                    id: job.id.clone(),
                    generation: job.generation,
                    op: if img.is_none() { "probe" } else { "recognize" }.into(),
                    image_png: img.as_ref().map(|v| v.png.clone()),
                };
                let output = worker_protocol::run(
                    &cap_path(&root),
                    &temp,
                    &req,
                    Duration::from_secs(60).saturating_sub(started.elapsed()),
                    || {
                        !control.stop.load(Ordering::SeqCst)
                            && control.epoch.load(Ordering::SeqCst) == epoch
                            && current(&root, &job)
                    },
                )?;
                if let Some(img) = &img {
                    img.geometry.check(output.width, output.height)?;
                }
                Ok(text::Envelope {
                    format: 2,
                    output,
                    geometry: img.map(|v| v.geometry),
                })
            })();
            if let Ok(s) = shared.lock() {
                if control.epoch.load(Ordering::SeqCst) == epoch && current(&root, &job) {
                    let result = result.and_then(|v| {
                        if source_current(&s, &job) {
                            Ok(v)
                        } else {
                            Err(err("OCR_SOURCE", "来源变化，结果未保存"))
                        }
                    });
                    if let Ok(c) = database(&root) {
                        let result=result.and_then(|v|{let used:i64=c.query_row("SELECT COALESCE(sum(length(CAST(output AS BLOB))),0) FROM jobs",[],|r|r.get(0)).map_err(sql_err)?;if used+serde_json::to_vec(&v).map_err(|e|err("OCR_PROTOCOL",e))?.len() as i64>64*1024*1024{Err(err("OCR_LIMIT","OCR 结果缓存已满，请清理后重试"))}else{Ok(v)}});
                        let (state, output, error) = match result {
                            Ok(v) => (
                                "succeeded",
                                serde_json::to_string(&v).unwrap(),
                                String::new(),
                            ),
                            Err(e) => ("failed", String::new(), e),
                        };
                        let _=c.execute("UPDATE jobs SET state=?,output=?,error=?,updated=? WHERE id=? AND generation=? AND state='running'",params![state,output,error,now(),job.id,job.generation]);
                    }
                }
            }
            control.busy.store(false, Ordering::SeqCst);
            notify();
        }
    });
}
pub fn resume(store: &Store) -> Result<Value> {
    let c = database(&store.root)?;
    let mut q=c.prepare("SELECT file_id FROM jobs WHERE state IN ('paused','interrupted','failed','cancelled') ORDER BY created LIMIT 50").map_err(sql_err)?;
    let ids = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    drop(q);
    let mut result = json!({"resumed":0,"failed":0});
    for fid in ids {
        let q = if fid == "@probe" {
            json!({"probe":true})
        } else {
            json!({"ids":[fid]})
        };
        let resumed = if pdf::source_id(&fid).is_some() {
            pdf::resume(store, &fid)
        } else {
            enqueue(store, &q)
        };
        match resumed {
            Ok(_) => result["resumed"] = json!(result["resumed"].as_i64().unwrap() + 1),
            Err(e) => {
                c.execute(
                    "UPDATE jobs SET state='failed',error=?,updated=? WHERE file_id=?",
                    params![e, now(), fid],
                )
                .map_err(sql_err)?;
                result["failed"] = json!(result["failed"].as_i64().unwrap() + 1);
            }
        }
    }
    Ok(result)
}
#[cfg(test)]
#[path = "ocr_tests.rs"]
mod tests;

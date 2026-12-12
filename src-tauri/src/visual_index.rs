//! Derived visual image vectors. No annotations or main-schema writes.
const CACHE_SPACE: &str =
    "a3db16e2f964b70b39dcef5b648500f2fafea845c6eeda05792b497867963d6e:rust-image-exif-png-v1";
use crate::{db::Store, fsops, model::*, visual_host};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};
fn safe(p: &Path) -> Result<()> {
    if p.exists() {
        let m = fs::symlink_metadata(p).map_err(|e| err("VISUAL_STORAGE", e))?;
        if fsops::is_link(&m) || !m.is_dir() {
            return Err(err("VISUAL_STORAGE", "缓存目录不可为链接"));
        }
    } else {
        fs::create_dir(p).map_err(|e| err("VISUAL_STORAGE", e))?;
    }
    Ok(())
}
fn corrupt(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(code, _) if matches!(code.code,
        rusqlite::ErrorCode::DatabaseCorrupt | rusqlite::ErrorCode::NotADatabase))
}
fn open_database(p: &Path) -> rusqlite::Result<Connection> {
    // Reject a broken header before SQLite can touch preserved WAL/SHM evidence.
    if let Ok(mut file) = fs::File::open(p) {
        let mut header = [0u8; 16];
        let length = file.read(&mut header).unwrap_or(0);
        if length > 0 && (length < 16 || &header != b"SQLite format 3\0") {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_NOTADB),
                None,
            ));
        }
    }
    let c = Connection::open(p)?;
    c.busy_timeout(std::time::Duration::from_secs(3))?;
    // Catch damaged pages as well as an invalid header before using cached rows.
    let check: String = c.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if check != "ok" {
        return Err(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
            Some(check),
        ));
    }
    c.execute_batch("PRAGMA journal_mode=WAL;CREATE TABLE IF NOT EXISTS vectors(space TEXT NOT NULL,file_id TEXT NOT NULL,revision TEXT NOT NULL,identity TEXT NOT NULL,digest TEXT NOT NULL,vector BLOB NOT NULL CHECK(length(vector)=2048),generation INTEGER NOT NULL,PRIMARY KEY(space,file_id));")?;
    Ok(c)
}
fn database(root: &Path) -> Result<Connection> {
    let parent = root.join("cache");
    let directory = parent.join("visual");
    safe(&parent)?;
    safe(&directory)?;
    // SQLite follows sidecar paths too. Reject every linked entry before opening it.
    for name in [
        "vectors.sqlite",
        "vectors.sqlite-wal",
        "vectors.sqlite-shm",
        "recovery.json",
    ] {
        let p = directory.join(name);
        match fs::symlink_metadata(&p) {
            Ok(m) if fsops::is_link(&m) || !m.is_file() => {
                return Err(err("VISUAL_STORAGE", "缓存文件不可为链接或目录"))
            }
            Ok(_) => (),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(err("VISUAL_STORAGE", e)),
        }
    }
    let path = directory.join("vectors.sqlite");
    match open_database(&path) {
        Ok(c) => Ok(c),
        Err(e) if corrupt(&e) => {
            // open_database has dropped its connection before moving DB + sidecars together.
            let canonical_parent = parent
                .canonicalize()
                .map_err(|e| err("VISUAL_STORAGE", e))?;
            let canonical_directory = directory
                .canonicalize()
                .map_err(|e| err("VISUAL_STORAGE", e))?;
            if canonical_directory.parent() != Some(canonical_parent.as_path()) {
                return Err(err("VISUAL_STORAGE", "缓存目录越界"));
            }
            let name = format!("visual.corrupt-{}", crate::model::id());
            fs::rename(&directory, parent.join(&name)).map_err(|e| err("VISUAL_STORAGE", e))?;
            safe(&directory)?;
            let notice = serde_json::json!({"recovered":true,"preservedDirectory":name,
                "reindexRequired":true});
            fs::write(directory.join("recovery.json"), notice.to_string())
                .map_err(|e| err("VISUAL_STORAGE", e))?;
            open_database(&path).map_err(sql_err)
        }
        Err(e) => Err(sql_err(e)),
    }
}
pub(crate) fn cache_status(root: &Path) -> Result<Value> {
    let _c = database(root)?;
    let path = root.join("cache/visual/recovery.json");
    if !path.exists() {
        return Ok(serde_json::json!({"recovered":false}));
    }
    let file = fs::File::open(path).map_err(|e| err("VISUAL_STORAGE", e))?;
    let mut bytes = Vec::new();
    file.take(4097)
        .read_to_end(&mut bytes)
        .map_err(|e| err("VISUAL_STORAGE", e))?;
    if bytes.len() > 4096 {
        return Err(err("VISUAL_STORAGE", "恢复记录超限"));
    }
    serde_json::from_slice(&bytes).map_err(|e| err("VISUAL_STORAGE", e))
}
pub(crate) fn cache_stamp(root: &Path) -> Result<String> {
    let c = database(root)?;
    let mut stmt=c.prepare("SELECT space,file_id,revision,identity,digest,vector,generation FROM vectors ORDER BY space,file_id").map_err(sql_err)?;
    let mut rows = stmt.query([]).map_err(sql_err)?;
    let mut hash = Sha256::new();
    let mut count = 0;
    while let Some(row) = rows.next().map_err(sql_err)? {
        count += 1;
        if count > 10000 {
            return Err(err("VISUAL_LIMIT", "视觉缓存超过容量限制"));
        }
        for i in 0..5 {
            let text: String = row.get(i).map_err(sql_err)?;
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text.as_bytes());
        }
        let vector: Vec<u8> = row.get(5).map_err(sql_err)?;
        hash.update((vector.len() as u64).to_le_bytes());
        hash.update(vector);
        hash.update(row.get::<_, i64>(6).map_err(sql_err)?.to_le_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}
pub(crate) fn source_digest(s: &Store, id: &str) -> Result<String> {
    Ok(source(s, id)?.digest)
}
pub(crate) struct Source {
    pub(crate) file: FileRecord,
    pub(crate) bytes: Vec<u8>,
    pub(crate) digest: String,
}
pub(crate) fn source(s: &Store, id: &str) -> Result<Source> {
    let f = s.file_metadata(id)?;
    let live: bool = s
        .conn
        .query_row(
            "SELECT removed_at IS NULL FROM files WHERE id=?",
            [id],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if !live || f.kind != "image" || f.status != "available" {
        return Err(err("VISUAL_SOURCE", "仅支持可用库内图片"));
    }
    let mut file = fs::File::open(&f.path).map_err(|e| err("VISUAL_SOURCE", e))?;
    let meta = file.metadata().map_err(|e| err("VISUAL_SOURCE", e))?;
    if meta.len() > 32 * 1024 * 1024
        || fsops::revision(&meta) != f.revision
        || fsops::identity(&file) != f.identity
    {
        return Err(err("VISUAL_SOURCE", "来源变化或文件超过 32 MiB"));
    }
    let mut bytes = vec![];
    file.by_ref()
        .take(32 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| err("VISUAL_SOURCE", e))?;
    if bytes.len() > 32 * 1024 * 1024 {
        return Err(err("VISUAL_LIMIT", "源文件超限"));
    }
    let digest = format!("{:x}", Sha256::digest(&bytes));
    let disk = fsops::inspect(Path::new(&f.path))?;
    if disk.revision != f.revision || disk.identity != f.identity {
        return Err(err("VISUAL_SOURCE", "读取期间来源变化"));
    }
    Ok(Source {
        file: f,
        bytes,
        digest,
    })
}
fn png(source: &Source) -> Result<Vec<u8>> {
    use image::ImageDecoder;
    let reader = image::ImageReader::new(Cursor::new(&source.bytes))
        .with_guessed_format()
        .map_err(|e| err("VISUAL_SOURCE", e))?;
    let mut decoder = reader.into_decoder().map_err(|e| err("VISUAL_SOURCE", e))?;
    let (w, h) = decoder.dimensions();
    if u64::from(w) * u64::from(h) > 40_000_000 {
        return Err(err("VISUAL_LIMIT", "图片超过 4000 万像素"));
    }
    let orientation = decoder.orientation().map_err(|e| err("VISUAL_SOURCE", e))?;
    let mut img =
        image::DynamicImage::from_decoder(decoder).map_err(|e| err("VISUAL_SOURCE", e))?;
    img.apply_orientation(orientation);
    let mut out = Cursor::new(vec![]);
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| err("VISUAL_SOURCE", e))?;
    if out.get_ref().len() > 8 * 1024 * 1024 {
        return Err(err("VISUAL_LIMIT", "编码位图超过 8 MiB"));
    }
    Ok(out.into_inner())
}
pub(crate) fn vector(v: &Value) -> Result<Vec<u8>> {
    if v["spaceId"] != visual_host::SPACE {
        return Err(err("VISUAL_PROTOCOL", "模型空间不符"));
    }
    let a = v["vector"]
        .as_array()
        .ok_or_else(|| err("VISUAL_PROTOCOL", "缺少向量"))?;
    if a.len() != 512 {
        return Err(err("VISUAL_PROTOCOL", "向量维度不符"));
    }
    let mut out = vec![];
    let mut norm = 0.;
    for n in a {
        let x = n
            .as_f64()
            .ok_or_else(|| err("VISUAL_PROTOCOL", "向量数值无效"))? as f32;
        if !x.is_finite() {
            return Err(err("VISUAL_PROTOCOL", "向量数值无效"));
        }
        norm += f64::from(x) * f64::from(x);
        out.extend(x.to_le_bytes());
    }
    if (norm - 1.).abs() > 0.0002 {
        return Err(err("VISUAL_PROTOCOL", "向量未归一化"));
    }
    Ok(out)
}
pub(crate) struct Prepared {
    source: Source,
    pub(crate) cached: bool,
}
pub(crate) fn prepare(s: &Store, id: &str) -> Result<Prepared> {
    let before = source(s, id)?;
    let c = database(&s.root)?;
    let existing:Option<Vec<u8>>=c.query_row("SELECT vector FROM vectors WHERE space=? AND file_id=? AND revision=? AND identity=? AND digest=?",params![CACHE_SPACE,id,before.file.revision,before.file.identity,before.digest],|r|r.get(0)).optional().map_err(sql_err)?;
    let exists = existing.is_some_and(|blob| {
        if blob.len() != 2048 {
            return false;
        }
        let values: Vec<f32> = blob
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let norm = values
            .iter()
            .map(|v| f64::from(*v) * f64::from(*v))
            .sum::<f64>();
        values.iter().all(|v| v.is_finite()) && (norm - 1.).abs() <= 0.0002
    });
    Ok(Prepared {
        source: before,
        cached: exists,
    })
}
// Presence-only preflight: a positive result is not a validity/authorization decision.
// Ranking still rechecks source bytes, revision, identity and vector validity.
pub(crate) fn has_candidates(root: &Path, ids: &[String]) -> Result<bool> {
    if ids.len() > 50 {
        return Err(err("VISUAL_LIMIT", "视觉排名每次最多核验 50 张图片"));
    }
    let c = database(root)?;
    for id in ids {
        let found: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM vectors WHERE space=? AND file_id=?)",
                params![CACHE_SPACE, id],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if found {
            return Ok(true);
        }
    }
    Ok(false)
}
pub(crate) fn rank(s: &Store, ids: &[String], query: &Value) -> Result<Vec<crate::semantic::Hit>> {
    if ids.len() > 50 {
        return Err(err("VISUAL_LIMIT", "视觉排名每次最多核验 50 张图片"));
    }
    let bytes = vector(query)?;
    let q: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let c = database(&s.root)?;
    let mut hits = vec![];
    for id in ids {
        let before = match source(s, id) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let raw:Option<Vec<u8>>=c.query_row("SELECT vector FROM vectors WHERE space=? AND file_id=? AND revision=? AND identity=? AND digest=?",params![CACHE_SPACE,id,before.file.revision,before.file.identity,before.digest],|r|r.get(0)).optional().map_err(sql_err)?;
        let Some(raw) = raw else { continue };
        if raw.len() != 2048 {
            continue;
        }
        let a: Vec<f32> = raw
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        let norm = a.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>();
        if a.iter().any(|x| !x.is_finite()) || (norm - 1.).abs() > 0.0002 {
            continue;
        }
        let score = a
            .iter()
            .zip(&q)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .clamp(-1., 1.);
        hits.push(crate::semantic::Hit {
            id: id.clone(),
            stamp: before.digest,
            score,
            snippet: String::new(),
            location: serde_json::Value::Null,
            start: 0,
        });
    }
    hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    Ok(hits)
}
pub(crate) fn input(prepared: &Prepared) -> Result<Vec<u8>> {
    png(&prepared.source)
}
pub(crate) fn commit(
    s: &Store,
    prepared: &Prepared,
    result: &Value,
    generation: i64,
    current: impl Fn() -> bool,
) -> Result<bool> {
    let blob = vector(result)?;
    let before = &prepared.source;
    let id = &before.file.id;
    let c = database(&s.root)?;
    let after = source(s, id)?;
    if before.digest != after.digest
        || before.file.revision != after.file.revision
        || before.file.identity != after.file.identity
    {
        return Err(err("VISUAL_SOURCE", "编码期间原件变化"));
    }
    let tx = c.unchecked_transaction().map_err(sql_err)?;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "编码结果已失效"));
    }
    let count: i64 = tx
        .query_row(
            "SELECT count(*) FROM vectors WHERE NOT(space=? AND file_id=?)",
            params![CACHE_SPACE, id],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if count >= 10000 {
        return Err(err("VISUAL_LIMIT", "视觉缓存达到 10000 份上限"));
    }
    tx.execute("INSERT INTO vectors VALUES(?,?,?,?,?,?,?) ON CONFLICT(space,file_id) DO UPDATE SET revision=excluded.revision,identity=excluded.identity,digest=excluded.digest,vector=excluded.vector,generation=excluded.generation",params![CACHE_SPACE,id,after.file.revision,after.file.identity,after.digest,blob,generation]).map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    Ok(true)
}
fn index_with(
    s: &Store,
    id: &str,
    generation: i64,
    current: impl Fn() -> bool,
    encode: impl FnOnce(&[u8]) -> Result<Value>,
) -> Result<bool> {
    if generation < 0 || !current() {
        return Err(err("VISUAL_CANCELLED", "任务已取消"));
    }
    let prepared = prepare(s, id)?;
    if prepared.cached {
        return if current() {
            Ok(false)
        } else {
            Err(err("VISUAL_CANCELLED", "任务已取消"))
        };
    }
    let data = input(&prepared)?;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "任务已取消"));
    }
    let result = encode(&data)?;
    commit(s, &prepared, &result, generation, current)
}
pub(crate) fn index_image(
    s: &Store,
    id: &str,
    generation: i64,
    current: impl Fn() -> bool,
) -> Result<bool> {
    let cap = crate::visual_capability::location(&s.root);
    index_with(s, id, generation, &current, |png| {
        visual_host::encode_image(&cap, png, generation, &current)
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::Cell;
    fn fixture() -> (fsops::TmpDir, Store, String) {
        let d = fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let p = d.path().join("image.png");
        image::RgbImage::new(20, 20).save(&p).unwrap();
        s.add_file(&fsops::inspect(&p).unwrap()).unwrap();
        let id = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        (d, s, id)
    }
    fn output() -> Value {
        let mut v = vec![0.; 512];
        v[0] = 1.;
        json!({"spaceId":visual_host::SPACE,"vector":v})
    }
    #[test]
    fn corrupt_database_recovers_without_touching_source() {
        let (d, s, id) = fixture();
        let before = fs::read(d.path().join("image.png")).unwrap();
        index_with(&s, &id, 1, || true, |_| Ok(output())).unwrap();
        let previous_stamp = cache_stamp(&s.root).unwrap();
        fs::write(
            s.root.join("cache/visual/vectors.sqlite"),
            b"not a sqlite database",
        )
        .unwrap();
        fs::write(
            s.root.join("cache/visual/extra-evidence.bin"),
            b"preserve me",
        )
        .unwrap();
        for name in ["vectors.sqlite-wal", "vectors.sqlite-shm"] {
            fs::write(s.root.join("cache/visual").join(name), b"sidecar evidence").unwrap();
        }
        assert!(!prepare(&s, &id).unwrap().cached);
        assert_ne!(cache_stamp(&s.root).unwrap(), previous_stamp);
        let notice = cache_status(&s.root).unwrap();
        let preserved = s
            .root
            .join("cache")
            .join(notice["preservedDirectory"].as_str().unwrap());
        assert_eq!(
            fs::read(preserved.join("vectors.sqlite")).unwrap(),
            b"not a sqlite database"
        );
        assert_eq!(
            fs::read(preserved.join("extra-evidence.bin")).unwrap(),
            b"preserve me"
        );
        for name in ["vectors.sqlite-wal", "vectors.sqlite-shm"] {
            assert_eq!(fs::read(preserved.join(name)).unwrap(), b"sidecar evidence");
        }
        assert!(notice["reindexRequired"].as_bool().unwrap());
        index_with(&s, &id, 1, || true, |_| Ok(output())).unwrap();
        assert!(prepare(&s, &id).unwrap().cached);
        assert_eq!(cache_status(&s.root).unwrap(), notice);
        assert_eq!(fs::read(d.path().join("image.png")).unwrap(), before);
        assert!(s.file_metadata(&id).is_ok());
    }
    #[test]
    fn only_sqlite_corruption_can_trigger_recovery() {
        for code in [
            rusqlite::ffi::SQLITE_BUSY,
            rusqlite::ffi::SQLITE_READONLY,
            rusqlite::ffi::SQLITE_CANTOPEN,
            rusqlite::ffi::SQLITE_IOERR,
        ] {
            assert!(!corrupt(&rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(code),
                None
            )));
        }
        assert!(corrupt(&rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
            None
        )));
    }
    #[test]
    fn cache_sidecar_directory_is_rejected_without_recovery() {
        let (_d, s, _id) = fixture();
        drop(database(&s.root).unwrap());
        fs::create_dir(s.root.join("cache/visual/vectors.sqlite-wal")).unwrap();
        assert!(cache_status(&s.root).is_err());
        assert!(!s.root.join("cache/visual/recovery.json").exists());
    }
    #[test]
    #[ignore = "Explicit bounded scale acceptance under repository qa; synthetic vectors, no model relevance claim"]
    fn scale_acceptance() {
        use std::time::Instant;
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let qa = if base.ends_with("core-harness") {
            base.join("../../../qa/visual-retrieval")
        } else {
            base.join("../qa/visual-retrieval")
        }
        .canonicalize()
        .unwrap();
        let workspace = qa.join(format!("scale-{}", crate::model::id()));
        fs::create_dir(&workspace).unwrap();
        let root = workspace.join("library");
        let mut s = Store::open(&root).unwrap();
        let mut ids = vec![];
        for i in 0..50 {
            let path = workspace.join(format!("scale-{i:03}.png"));
            image::RgbImage::new(20, 20).save(&path).unwrap();
            s.add_file(&fsops::inspect(&path).unwrap()).unwrap();
            let id: String = s
                .conn
                .query_row(
                    "SELECT id FROM files WHERE name=?",
                    [format!("scale-{i:03}.png")],
                    |r| r.get(0),
                )
                .unwrap();
            index_with(&s, &id, 1, || true, |_| Ok(output())).unwrap();
            ids.push(id);
        }
        let mut rank_ms = vec![];
        for _ in 0..5 {
            let start = Instant::now();
            let hits = rank(&s, &ids, &output()).unwrap();
            assert_eq!(hits.len(), 50);
            assert!(hits.iter().all(|h| (h.score - 1.).abs() < 1e-6));
            rank_ms.push(start.elapsed().as_secs_f64() * 1000.);
        }
        assert!(rank(&s, &vec![ids[0].clone(); 51], &output()).is_err());
        let c = database(&root).unwrap();
        let tx = c.unchecked_transaction().unwrap();
        let mut blob = vec![0u8; 2048];
        blob[..4].copy_from_slice(&1f32.to_le_bytes());
        for i in 0..9950 {
            tx.execute(
                "INSERT INTO vectors VALUES(?,?,?,?,?,?,?)",
                params![
                    CACHE_SPACE,
                    format!("synthetic-{i}"),
                    "revision",
                    "identity",
                    "0".repeat(64),
                    blob,
                    1
                ],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        assert_eq!(
            c.query_row("SELECT count(*) FROM vectors", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            10000
        );
        let mut hash_ms = vec![];
        for _ in 0..3 {
            let start = Instant::now();
            let _ = cache_stamp(&root).unwrap();
            hash_ms.push(start.elapsed().as_secs_f64() * 1000.);
        }
        let extra = workspace.join("extra.png");
        image::RgbImage::new(20, 20).save(&extra).unwrap();
        s.add_file(&fsops::inspect(&extra).unwrap()).unwrap();
        let id: String = s
            .conn
            .query_row("SELECT id FROM files WHERE name='extra.png'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert!(index_with(&s, &id, 2, || true, |_| Ok(output())).is_err());
        c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        let report = serde_json::json!({"stage":"V02","scope":"synthetic cache scale, not model throughput or real architectural relevance","vectors":10000,"rawVectorBytes":20480000,"sqliteBytes":fs::metadata(root.join("cache/visual/vectors.sqlite")).unwrap().len(),"rank50SamplesMs":rank_ms,"hash10000SamplesMs":hash_ms,"overflowRejected":true,"candidate51Rejected":true,"root":root});
        fs::write(
            qa.join("scale-result.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
        println!("{report}");
    }
    #[test]
    fn commit_reuse_and_vector_validation() {
        let (_d, s, id) = fixture();
        assert!(index_with(&s, &id, 1, || true, |_| Ok(output())).unwrap());
        assert!(!index_with(&s, &id, 2, || true, |_| panic!("must reuse")).unwrap());
        assert!(vector(&json!({"spaceId":visual_host::SPACE,"vector":vec![0.;512]})).is_err());
    }
    #[test]
    fn corrupt_cache_is_rebuilt() {
        let (_d, s, id) = fixture();
        index_with(&s, &id, 1, || true, |_| Ok(output())).unwrap();
        database(&s.root)
            .unwrap()
            .execute("UPDATE vectors SET vector=?", [vec![0u8; 2048]])
            .unwrap();
        assert!(index_with(&s, &id, 2, || true, |_| Ok(output())).unwrap());
    }
    #[test]
    fn cancelled_and_changed_source_never_commit() {
        let (d, s, id) = fixture();
        let active = Cell::new(true);
        assert!(index_with(
            &s,
            &id,
            1,
            || active.get(),
            |_| {
                active.set(false);
                Ok(output())
            }
        )
        .is_err());
        assert_eq!(
            database(&s.root)
                .unwrap()
                .query_row("SELECT count(*) FROM vectors", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(index_with(
            &s,
            &id,
            2,
            || true,
            |_| {
                fs::write(d.path().join("image.png"), b"changed").unwrap();
                Ok(output())
            }
        )
        .is_err());
    }
    #[test]
    #[ignore = "Explicit approved qa runtime only"]
    fn real_image_cache() {
        let (_d, s, id) = fixture();
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cap = if root.ends_with("core-harness") {
            root.join("../../../qa/visual-encoder/private-capability")
        } else {
            root.join("../qa/visual-encoder/private-capability")
        };
        assert!(index_with(
            &s,
            &id,
            8,
            || true,
            |png| visual_host::encode_image(&cap, png, 8, || true)
        )
        .unwrap());
        assert!(!index_with(&s, &id, 9, || true, |_| panic!("cache reuse")).unwrap());
    }
}

// F02 reads existing derived rows without creating/rebuilding the cache.
pub(crate) fn preference_vector(s:&Store,id:&str)->Result<(String,Option<Value>)> {
 let before=source(s,id)?;
 let Some(c)=crate::preference_signals::open_cache(&s.root,"visual")? else {return Ok((before.digest,None))};
 let raw:Option<Vec<u8>>=c.query_row("SELECT vector FROM vectors WHERE space=? AND file_id=? AND revision=? AND identity=? AND digest=?",params![CACHE_SPACE,id,before.file.revision,before.file.identity,before.digest],|r|r.get(0)).optional().map_err(sql_err)?;
 let value=raw.filter(|b|b.len()==2048).map(|b|serde_json::json!({"spaceId":crate::visual_host::SPACE,"vector":b.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect::<Vec<_>>()})).filter(|v|vector(v).is_ok());
 let after=source(s,id)?;if before.digest!=after.digest || before.file.revision!=after.file.revision || before.file.identity!=after.file.identity {return Err(err("PREFERENCE_STALE","读取向量期间来源变化"));}
 Ok((before.digest,value))
}

//! Local, rebuildable f32-LE vectors keyed by exact input hash and model space.
use crate::{
    db::Store,
    model::*,
    semantic::{self, Config},
};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

pub const FORMAT: i64 = 2;
pub const ENCODER: &str = "l2-f32le-v1";
pub fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}
pub fn space_id(profile: &str, dimension: usize) -> String {
    hash(&format!(
        "model-space-v1\n{profile}\n{dimension}\n{ENCODER}"
    ))
}
pub fn encode(vector: &[f32]) -> Result<Vec<u8>> {
    Ok(semantic::normalized(vector)?
        .iter()
        .flat_map(|v| v.to_le_bytes())
        .collect())
}
pub fn decode(bytes: &[u8], dimension: usize) -> Result<Vec<f32>> {
    if dimension == 0 || dimension > semantic::MAX_DIM || bytes.len() != dimension * 4 {
        return Err(err(
            "SEMANTIC_CACHE",
            "向量 BLOB 长度与维数不一致，请清理后重建",
        ));
    }
    let vector: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let norm: f64 = vector.iter().map(|v| (*v as f64).powi(2)).sum();
    if vector.iter().any(|v| !v.is_finite()) || !norm.is_finite() || (norm - 1.).abs() > 0.0001 {
        return Err(err(
            "SEMANTIC_CACHE",
            "向量 BLOB 非有限单位向量，请清理后重建",
        ));
    }
    Ok(vector)
}
const SCHEMA: &str="CREATE TABLE IF NOT EXISTS semantic.embedding_meta(id INTEGER PRIMARY KEY CHECK(id=1),format INTEGER NOT NULL,migrated INTEGER NOT NULL DEFAULT 0,rejected INTEGER NOT NULL DEFAULT 0);
    INSERT OR IGNORE INTO semantic.embedding_meta(id,format) VALUES(1,2);
    CREATE TABLE IF NOT EXISTS semantic.spaces(id TEXT PRIMARY KEY,profile_key TEXT UNIQUE NOT NULL,dimension INTEGER NOT NULL,normalized INTEGER NOT NULL,encoder_version TEXT NOT NULL);
    CREATE TABLE IF NOT EXISTS semantic.embeddings(chunk_hash TEXT NOT NULL,model_space_id TEXT NOT NULL,vector BLOB NOT NULL,dimension INTEGER NOT NULL,normalized INTEGER NOT NULL,encoder_version TEXT NOT NULL,PRIMARY KEY(chunk_hash,model_space_id));
    CREATE TABLE IF NOT EXISTS semantic.samples(file_id TEXT NOT NULL,stamp TEXT NOT NULL,model_key TEXT NOT NULL,slot INTEGER NOT NULL,start INTEGER NOT NULL,text TEXT NOT NULL,location TEXT NOT NULL,chunk_hash TEXT NOT NULL,space_id TEXT NOT NULL,PRIMARY KEY(file_id,model_key,slot));";

pub fn attach(store: &Store) -> Result<()> {
    let legacy: bool = store
        .conn
        .query_row(
            "SELECT count(*)>0 FROM pragma_table_info('samples','semantic') WHERE name='vector'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    store
        .conn
        .execute_batch("SAVEPOINT embedding_upgrade")
        .map_err(sql_err)?;
    let result = (|| {
        if legacy {
            store
                .conn
                .execute_batch("ALTER TABLE semantic.samples RENAME TO samples_legacy")
                .map_err(sql_err)?;
        }
        store.conn.execute_batch(SCHEMA).map_err(sql_err)?;
        if legacy {
            let mut st=store.conn.prepare("SELECT file_id,stamp,model_key,slot,start,text,location,vector,dim FROM semantic.samples_legacy ORDER BY model_key,file_id,slot").map_err(sql_err)?;
            let rows = st
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, usize>(8)?,
                    ))
                })
                .map_err(sql_err)?;
            let (mut migrated, mut rejected) = (0, 0);
            for row in rows {
                let (id, stamp, profile, slot, start, text, location, raw, dim) =
                    row.map_err(sql_err)?;
                store
                    .conn
                    .execute_batch("SAVEPOINT migrate_embedding_row")
                    .map_err(sql_err)?;
                let valid = (|| {
                    if !(0..3).contains(&slot)
                        || start < 0
                        || text.trim().is_empty()
                        || text.chars().count() > 1000
                        || serde_json::from_str::<Value>(&location).is_err()
                    {
                        return Err(err("SEMANTIC_CACHE", "旧缓存片段字段无效"));
                    }
                    let v: Vec<f32> =
                        serde_json::from_str(&raw).map_err(|e| err("SEMANTIC_CACHE", e))?;
                    if v.len() != dim {
                        return Err(err("SEMANTIC_DIMENSION", "旧缓存维数不一致"));
                    }
                    let bytes = encode(&v)?;
                    let space = ensure_space(&store.conn, &profile, dim)?;
                    let h = hash(&text);
                    store
                        .conn
                        .execute(
                            "INSERT OR IGNORE INTO semantic.embeddings VALUES(?,?,?,?,1,?)",
                            params![h, space, bytes, dim as i64, ENCODER],
                        )
                        .map_err(sql_err)?;
                    store
                        .conn
                        .execute(
                            "INSERT INTO semantic.samples VALUES(?,?,?,?,?,?,?,?,?)",
                            params![id, stamp, profile, slot, start, text, location, h, space],
                        )
                        .map_err(sql_err)?;
                    if payload_bytes(&store.conn)? > semantic::CACHE_BUDGET {
                        return Err(err("SEMANTIC_LIMIT", "旧向量缓存超出预算"));
                    }
                    Ok(())
                })();
                if let Err(e) = valid {
                    store
                        .conn
                        .execute_batch(
                            "ROLLBACK TO migrate_embedding_row; RELEASE migrate_embedding_row",
                        )
                        .map_err(sql_err)?;
                    if ![
                        "SEMANTIC_CACHE:",
                        "SEMANTIC_RESPONSE:",
                        "SEMANTIC_DIMENSION:",
                        "SEMANTIC_LIMIT:",
                    ]
                    .iter()
                    .any(|prefix| e.starts_with(prefix))
                    {
                        return Err(e);
                    }
                    rejected += 1;
                } else {
                    store
                        .conn
                        .execute_batch("RELEASE migrate_embedding_row")
                        .map_err(sql_err)?;
                    migrated += 1;
                }
            }
            drop(st);
            store
                .conn
                .execute(
                    "UPDATE semantic.embedding_meta SET migrated=?,rejected=? WHERE id=1",
                    params![migrated, rejected],
                )
                .map_err(sql_err)?;
            store
                .conn
                .execute_batch("DROP TABLE semantic.samples_legacy")
                .map_err(sql_err)?;
        }
        Ok(())
    })();
    match result {
        Ok(()) => store
            .conn
            .execute_batch("RELEASE embedding_upgrade")
            .map_err(sql_err),
        Err(e) => {
            let _ = store
                .conn
                .execute_batch("ROLLBACK TO embedding_upgrade; RELEASE embedding_upgrade");
            Err(e)
        }
    }
}

pub fn ensure_space(
    conn: &rusqlite::Connection,
    profile: &str,
    dimension: usize,
) -> Result<String> {
    let id = space_id(profile, dimension);
    let existing: Option<(String, usize, i64, String)> = conn
        .query_row(
            "SELECT id,dimension,normalized,encoder_version FROM semantic.spaces WHERE profile_key=?",
            [profile],
            |r| Ok((r.get(0)?, r.get(1)?,r.get(2)?,r.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    if existing
        .as_ref()
        .is_some_and(|(old, dim, _, _)| old != &id || *dim != dimension)
    {
        return Err(err(
            "SEMANTIC_DIMENSION",
            "模型向量维数变化，请指定新模型版本或清理缓存后重建",
        ));
    }
    if existing
        .as_ref()
        .is_some_and(|(_, _, normalized, encoder)| *normalized != 1 || encoder != ENCODER)
    {
        return Err(err("SEMANTIC_CACHE", "模型空间编码不兼容，请清理后重建"));
    }
    conn.execute(
        "INSERT OR IGNORE INTO semantic.spaces VALUES(?,?,?,1,?)",
        params![id, profile, dimension as i64, ENCODER],
    )
    .map_err(sql_err)?;
    Ok(id)
}
pub fn payload_bytes(conn: &rusqlite::Connection) -> Result<i64> {
    let base:i64=conn.query_row("SELECT (SELECT coalesce(sum(length(vector)+length(chunk_hash)+length(model_space_id)+length(encoder_version)+16),0) FROM semantic.embeddings)+(SELECT coalesce(sum(length(CAST(text AS BLOB))+length(CAST(location AS BLOB))+length(chunk_hash)+length(space_id)+length(file_id)+length(stamp)+length(model_key)+24),0) FROM semantic.samples)+(SELECT coalesce(sum(length(id)+length(profile_key)+length(encoder_version)+16),0) FROM semantic.spaces)",[],|r|r.get(0)).map_err(sql_err)?;
    let batches: bool = conn
        .query_row(
            "SELECT count(*)>0 FROM semantic.sqlite_master WHERE type='table' AND name='runs'",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let extra = if batches {
        conn.query_row("SELECT (SELECT coalesce(sum(length(CAST(plan AS BLOB))+length(model_key)+length(error)+64),0) FROM semantic.runs)+(SELECT coalesce(sum(length(file_id)+length(model_key)+length(stamp)+length(projection)+64),0) FROM semantic.coverage)+(SELECT coalesce(sum(length(file_id)+length(stamp)+length(model_key)+length(chunk_hash)+length(vector)+16),0) FROM semantic.staged)+(SELECT coalesce(sum(length(file_id)+length(revision)+length(identity)+length(body_hash)+length(stamp)+48),0) FROM semantic.run_files)",[],|r|r.get::<_,i64>(0)).map_err(sql_err)?
    } else {
        0
    };
    Ok(base + extra)
}
pub fn cached(store: &Store, c: &Config, text: &str) -> Result<Option<Vec<f32>>> {
    let row:Option<(Option<Vec<u8>>,usize,i64,String,String)>=store.conn.query_row("SELECT e.vector,e.dimension,e.normalized,e.encoder_version,m.id FROM semantic.embeddings e JOIN semantic.spaces m ON m.id=e.model_space_id WHERE m.profile_key=? AND e.chunk_hash=? AND m.normalized=1 AND m.encoder_version=? AND m.dimension=e.dimension",params![c.stamp(),hash(text),ENCODER],|r|Ok((match r.get_ref(0)? {rusqlite::types::ValueRef::Blob(v)=>Some(v.to_vec()),_=>None},r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(sql_err)?;
    Ok(row.and_then(|(bytes, dim, normalized, encoder, space)| {
        if normalized != 1 || encoder != ENCODER || space != space_id(&c.stamp(), dim) {
            return None;
        }
        decode(&bytes?, dim).ok()
    }))
}
pub struct MatrixRow {
    pub vector_offset: usize,
    pub id: String,
    pub stamp: String,
    pub start: i64,
    pub text: String,
    pub location: Value,
}
pub struct Matrix {
    pub key: String,
    pub dimension: usize,
    pub values: Vec<f32>,
    pub rows: Vec<MatrixRow>,
}
#[derive(Default)]
pub struct MatrixCache {
    pub matrix: RefCell<Option<Arc<Matrix>>>,
    #[cfg(test)]
    pub loads: std::cell::Cell<usize>,
}
pub fn matrix(
    store: &Store,
    c: &Config,
    q: &Query,
    current: &HashMap<String, String>,
    dimension: usize,
) -> Result<Arc<Matrix>> {
    let range = crate::filter_spec::FilterSpec::compile(q)?;
    let mut stamps: Vec<_> = current.iter().collect();
    stamps.sort();
    let mut versions = vec![];
    for schema in ["main", "search", "semantic"] {
        versions.push(
            store
                .conn
                .query_row(&format!("PRAGMA {schema}.data_version"), [], |r| {
                    r.get::<_, i64>(0)
                })
                .map_err(sql_err)?,
        );
    }
    let changes: i64 = store
        .conn
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .map_err(sql_err)?;
    let key = format!(
        "{}:{dimension}:{versions:?}:{changes}:{stamps:?}",
        c.stamp()
    );
    if let Some(old) = store
        .embedding_cache
        .matrix
        .borrow()
        .as_ref()
        .filter(|m| m.key == key)
    {
        return Ok(old.clone());
    }
    let sql=format!("SELECT s.file_id,s.stamp,s.start,s.text,s.location,s.chunk_hash,s.space_id,e.vector,e.dimension,e.normalized,e.encoder_version,m.dimension,m.profile_key,m.normalized,m.encoder_version FROM semantic.samples s JOIN files f ON f.id=s.file_id LEFT JOIN semantic.embeddings e ON e.chunk_hash=s.chunk_hash AND e.model_space_id=s.space_id LEFT JOIN semantic.spaces m ON m.id=s.space_id {} AND s.model_key=? ORDER BY s.file_id,s.start",range.sql);
    let mut args = range.args;
    args.push(crate::db::sv(c.stamp()));
    let mut st = store.conn.prepare(&sql).map_err(sql_err)?;
    let mut rows = st
        .query(rusqlite::params_from_iter(args.iter()))
        .map_err(sql_err)?;
    let mut loaded = Matrix {
        key,
        dimension,
        values: vec![],
        rows: vec![],
    };
    let mut offsets = HashMap::new();
    while let Some(row) = rows.next().map_err(sql_err)? {
        let id: String = row.get(0).map_err(sql_err)?;
        let stamp: String = row.get(1).map_err(sql_err)?;
        if current.get(&id) != Some(&stamp) {
            continue;
        }
        let dim: Option<usize> = row.get(8).map_err(sql_err)?;
        let dim = dim.ok_or_else(|| err("SEMANTIC_CACHE", "片段向量缺失，请重建缓存"))?;
        let space: String = row.get(6).map_err(sql_err)?;
        if dim != dimension {
            return Err(err(
                "SEMANTIC_DIMENSION",
                "模型向量维数变化，请指定新模型版本或清理缓存后重建",
            ));
        }
        if row.get::<_, Option<i64>>(13).map_err(sql_err)? != Some(1)
            || row
                .get::<_, Option<String>>(14)
                .map_err(sql_err)?
                .as_deref()
                != Some(ENCODER)
            || row.get::<_, Option<usize>>(11).map_err(sql_err)? != Some(dim)
            || row
                .get::<_, Option<String>>(12)
                .map_err(sql_err)?
                .as_deref()
                != Some(c.stamp().as_str())
            || space != space_id(&c.stamp(), dim)
            || row.get::<_, i64>(9).map_err(sql_err)? != 1
            || row.get::<_, String>(10).map_err(sql_err)? != ENCODER
        {
            return Err(err("SEMANTIC_CACHE", "模型空间或编码不兼容"));
        }
        let text: String = row.get(3).map_err(sql_err)?;
        if row.get::<_, String>(5).map_err(sql_err)? != hash(&text) {
            return Err(err("SEMANTIC_CACHE", "片段哈希不一致"));
        }
        let h = hash(&text);
        let vector_offset = if let Some(offset) = offsets.get(&h) {
            *offset
        } else {
            let offset = loaded.values.len();
            loaded
                .values
                .extend(decode(&row.get::<_, Vec<u8>>(7).map_err(sql_err)?, dim)?);
            offsets.insert(h, offset);
            offset
        };
        if loaded.values.len() * 4 > semantic::CACHE_BUDGET as usize {
            return Err(err("SEMANTIC_LIMIT", "查询向量矩阵超过内存预算"));
        }
        loaded.rows.push(MatrixRow {
            vector_offset,
            id,
            stamp,
            start: row.get(2).map_err(sql_err)?,
            text,
            location: serde_json::from_str(&row.get::<_, String>(4).map_err(sql_err)?)
                .unwrap_or(Value::Null),
        });
    }
    let loaded = Arc::new(loaded);
    *store.embedding_cache.matrix.borrow_mut() = Some(loaded.clone());
    #[cfg(test)]
    store
        .embedding_cache
        .loads
        .set(store.embedding_cache.loads.get() + 1);
    Ok(loaded)
}
pub fn status(store: &Store) -> Result<Value> {
    let (format, migrated, rejected): (i64, i64, i64) = store
        .conn
        .query_row(
            "SELECT format,migrated,rejected FROM semantic.embedding_meta WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(sql_err)?;
    let (vectors,spaces):(i64,i64)=store.conn.query_row("SELECT (SELECT count(*) FROM semantic.embeddings),(SELECT count(*) FROM semantic.spaces)",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_err)?;
    Ok(
        json!({"format":format,"encoding":ENCODER,"vectors":vectors,"modelSpaces":spaces,"migrated":migrated,"rejectedLegacyRows":rejected,"payloadBytes":payload_bytes(&store.conn)?,"matrixLoaded":store.embedding_cache.matrix.borrow().is_some()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn f32_le_codec_is_exact_bounded_and_checked() {
        let bytes = encode(&[3., 4.]).unwrap();
        assert_eq!(bytes, [0.6f32.to_le_bytes(), 0.8f32.to_le_bytes()].concat());
        assert_eq!(decode(&bytes, 2).unwrap(), vec![0.6, 0.8]);
        for bad in [
            vec![],
            vec![0; 7],
            vec![0; 8],
            f32::NAN.to_le_bytes().to_vec(),
            f32::INFINITY.to_le_bytes().to_vec(),
            2f32.to_le_bytes().to_vec(),
        ] {
            assert!(decode(&bad, if bad.len() == 8 { 2 } else { 1 }).is_err());
        }
        assert!(decode(&bytes, semantic::MAX_DIM + 1).is_err());
        assert!(encode(&[0., 0.]).is_err());
        assert!(encode(&[f32::INFINITY]).is_err());
    }
    #[test]
    fn model_space_contains_profile_dimension_and_storage_encoder() {
        assert_ne!(space_id("a", 2), space_id("b", 2));
        assert_ne!(space_id("a", 2), space_id("a", 3));
        assert_eq!(space_id("a", 2), space_id("a", 2));
        assert_ne!(hash("Ａ"), hash("A"));
        assert_ne!(hash("e\u{301}"), hash("é"));
    }
}

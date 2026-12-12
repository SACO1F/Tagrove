//! Derived region vectors only. Never stored in the user reference tables.
use crate::{db::Store, model::*, visual_region::Prepared};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

const SPACE: &str = "upright-regions-v1";
const DDL: &str = "CREATE TABLE region_vectors(key TEXT PRIMARY KEY NOT NULL,metadata TEXT NOT NULL,vector BLOB NOT NULL CHECK(length(vector)=2048))";

fn database(root: &Path) -> Result<Connection> {
    let directory = root.join("cache").join("visual-regions");
    for path in [root.to_path_buf(), root.join("cache"), directory.clone()] {
        if !path.exists() {
            std::fs::create_dir(&path).map_err(|e| err("VISUAL_STORAGE", e))?;
        }
        let m = std::fs::symlink_metadata(path).map_err(|e| err("VISUAL_STORAGE", e))?;
        if !m.is_dir() || crate::fsops::is_link(&m) {
            return Err(err("VISUAL_STORAGE", "区域缓存目录不可为链接或文件"));
        }
    }
    let path = directory.join("vectors.sqlite");
    let fresh = !path.exists();
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let file = directory.join(format!("vectors.sqlite{suffix}"));
        if let Ok(m) = std::fs::symlink_metadata(&file) {
            if !m.is_file() || crate::fsops::is_link(&m) {
                return Err(err("VISUAL_STORAGE", "区域缓存文件不可为链接或目录"));
            }
        }
    }
    let c = Connection::open(path).map_err(sql_err)?;
    c.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(sql_err)?;
    if fresh {
        c.execute_batch(&format!(
            "BEGIN IMMEDIATE;{DDL};PRAGMA user_version=1;COMMIT;"
        ))
        .map_err(sql_err)?;
    }
    let version: i64 = c
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    let schema: Option<String> = c
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='region_vectors'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if version != 1 || schema.as_deref() != Some(DDL) {
        return Err(err("VISUAL_STORAGE", "区域缓存结构不兼容"));
    }
    Ok(c)
}
fn identity(p: &Prepared) -> (String, String) {
    let metadata=json!({"cacheSpace":SPACE,"modelSpace":crate::visual_host::SPACE,
        "fileId":p.source.file_id,"revision":p.source.revision,"identity":p.source.identity,
        "sourceDigest":p.source_digest,"cropDigest":p.crop_digest,"preprocessing":p.preprocessing,
        "pixels":[p.pixels.x,p.pixels.y,p.pixels.width,p.pixels.height,p.pixels.image_width,p.pixels.image_height]}).to_string();
    (
        format!("{:x}", Sha256::digest(metadata.as_bytes())),
        metadata,
    )
}
pub(crate) fn lookup(store: &Store, p: &Prepared) -> Result<Option<Value>> {
    crate::visual_region::validate(store, p)?;
    let (key, metadata) = identity(p);
    let c = database(&store.root)?;
    let row: Option<(String, Vec<u8>)> = c
        .query_row(
            "SELECT metadata,vector FROM region_vectors WHERE key=?",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((saved, bytes)) = row else {
        return Ok(None);
    };
    if saved != metadata || bytes.len() != 2048 {
        return Ok(None);
    }
    let values: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
        .collect();
    let value = json!({"spaceId":crate::visual_host::SPACE,"vector":values});
    if crate::visual_index::vector(&value).is_err() {
        return Ok(None);
    }
    crate::visual_region::validate(store, p)?;
    Ok(Some(value))
}
pub(crate) fn commit(store: &Store, p: &Prepared, value: &Value) -> Result<()> {
    let bytes = crate::visual_index::vector(value)?;
    crate::visual_region::validate(store, p)?;
    let (key, metadata) = identity(p);
    let mut c = database(&store.root)?;
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(sql_err)?;
    let count: i64 = tx
        .query_row("SELECT count(*) FROM region_vectors", [], |r| r.get(0))
        .map_err(sql_err)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM region_vectors WHERE key=?)",
            [&key],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if count >= 10000 && !exists {
        return Err(err("VISUAL_LIMIT", "区域缓存达到10000份上限"));
    }
    tx.execute(
        "INSERT OR REPLACE INTO region_vectors VALUES(?,?,?)",
        params![key, metadata, bytes],
    )
    .map_err(sql_err)?;
    crate::visual_region::validate(store, p)?;
    tx.commit().map_err(sql_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence_refs::{ImageSource, Rect};
    fn fixture() -> (tempfile::TempDir, Store, Prepared, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let path = t.path().join("picture.png");
        image::RgbImage::from_pixel(8, 4, image::Rgb([60, 80, 100]))
            .save(&path)
            .unwrap();
        let mut s = Store::open(&t.path().join("library")).unwrap();
        s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let id: String = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let f = s.file_metadata(&id).unwrap();
        let p = crate::visual_region::prepare(
            &s,
            &ImageSource {
                file_id: id,
                revision: f.revision,
                identity: f.identity,
            },
            &Rect {
                x: 0.,
                y: 0.,
                width: 0.5,
                height: 1.,
            },
        )
        .unwrap();
        (t, s, p, path)
    }
    fn vector() -> Value {
        let mut a = vec![0.; 512];
        a[0] = 1.;
        json!({"spaceId":crate::visual_host::SPACE,"vector":a})
    }
    #[test]
    fn reuse_survives_reopen_and_regions_and_versions_do_not_mix() {
        let (_t, s, mut p, _) = fixture();
        assert!(lookup(&s, &p).unwrap().is_none());
        commit(&s, &p, &vector()).unwrap();
        assert_eq!(lookup(&s, &p).unwrap().unwrap(), vector());
        let other = Store::open(&s.root).unwrap();
        assert!(lookup(&other, &p).unwrap().is_some());
        let other_region = crate::visual_region::prepare(
            &s,
            &p.source,
            &Rect {
                x: 0.5,
                y: 0.,
                width: 0.5,
                height: 1.,
            },
        )
        .unwrap();
        // Uniform pixels produce the same PNG; location must still separate keys.
        assert_eq!(other_region.crop_digest, p.crop_digest);
        assert!(lookup(&s, &other_region).unwrap().is_none());
        p.preprocessing = "future-version";
        assert!(lookup(&s, &p).unwrap().is_none());
    }
    #[test]
    fn corrupt_vector_is_a_miss_and_replacement_repairs_it() {
        let (_t, s, p, _) = fixture();
        commit(&s, &p, &vector()).unwrap();
        database(&s.root)
            .unwrap()
            .execute("UPDATE region_vectors SET vector=?", [vec![0u8; 2048]])
            .unwrap();
        assert!(lookup(&s, &p).unwrap().is_none());
        commit(&s, &p, &vector()).unwrap();
        assert!(lookup(&s, &p).unwrap().is_some());
    }
    #[test]
    fn changed_source_rejects_lookup_and_commit() {
        let (_t, s, p, path) = fixture();
        commit(&s, &p, &vector()).unwrap();
        std::fs::write(path, b"changed").unwrap();
        assert!(lookup(&s, &p).is_err());
        assert!(commit(&s, &p, &vector()).is_err());
    }
    #[test]
    fn sidecar_directory_and_unknown_schema_are_rejected() {
        let (_t, s, p, _) = fixture();
        commit(&s, &p, &vector()).unwrap();
        std::fs::create_dir(s.root.join("cache/visual-regions/vectors.sqlite-wal")).unwrap();
        assert!(lookup(&s, &p).is_err());
        let (_u, other, region, _) = fixture();
        commit(&other, &region, &vector()).unwrap();
        database(&other.root)
            .unwrap()
            .pragma_update(None, "user_version", 99)
            .unwrap();
        assert!(lookup(&other, &region).is_err());
    }
    #[test]
    fn invalid_space_and_corrupt_database_are_not_successes() {
        let (_t, s, p, _) = fixture();
        let mut v = vector();
        v["spaceId"] = json!("wrong");
        assert!(commit(&s, &p, &v).is_err());
        commit(&s, &p, &vector()).unwrap();
        std::fs::write(
            s.root.join("cache/visual-regions/vectors.sqlite"),
            b"broken",
        )
        .unwrap();
        assert!(lookup(&s, &p).is_err());
        assert!(s.root.join("library.sqlite").exists());
    }
    #[test]
    fn capacity_refuses_new_entries_but_allows_existing_repair() {
        let (_t, s, mut p, _) = fixture();
        commit(&s, &p, &vector()).unwrap();
        let mut c = database(&s.root).unwrap();
        let tx = c.transaction().unwrap();
        for i in 0..9999 {
            tx.execute(
                "INSERT INTO region_vectors VALUES(?,?,?)",
                params![format!("fixture-{i}"), "{}", vec![0u8; 2048]],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        commit(&s, &p, &vector()).unwrap();
        p.preprocessing = "new-key";
        assert!(commit(&s, &p, &vector())
            .unwrap_err()
            .contains("VISUAL_LIMIT"));
    }
}

/// Read-only crop identity for a single preference resolution. Holds no pixels or vector.
pub(crate) struct PreferenceCrop {
    source: crate::evidence_refs::ImageSource,
    digest: String,
    key: String,
    metadata: String,
}
impl PreferenceCrop {
    pub(crate) fn from_prepared(prepared: &Prepared) -> Self {
        let (key, metadata) = identity(prepared);
        Self {
            source: prepared.source.clone(),
            digest: prepared.source_digest.clone(),
            key,
            metadata,
        }
    }

    pub(crate) fn source_digest(&self) -> &str {
        &self.digest
    }

    pub(crate) fn read(&self, store: &Store) -> Result<Option<Value>> {
        crate::visual_region::validate_source(store, &self.source, &self.digest)?;
        let Some(cache) = crate::preference_signals::open_cache(&store.root, "visual-regions")?
        else {
            return Ok(None);
        };
        let row: Option<(String, Vec<u8>)> = cache
            .query_row(
                "SELECT metadata,vector FROM region_vectors WHERE key=?",
                [&self.key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(sql_err)?;
        let value = row
            .filter(|(metadata, bytes)| metadata == &self.metadata && bytes.len() == 2048)
            .map(|(_, bytes)| {
                let vector: Vec<f32> = bytes
                    .chunks_exact(4)
                    .map(|part| f32::from_le_bytes(part.try_into().unwrap()))
                    .collect();
                json!({"spaceId":crate::visual_host::SPACE,"vector":vector})
            })
            .filter(|value| crate::visual_index::vector(value).is_ok());
        crate::visual_region::validate_source(store, &self.source, &self.digest)?;
        Ok(value)
    }
}

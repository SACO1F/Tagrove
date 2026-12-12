//! Rebuildable chunk cache, independent of the authoritative library schema.
use crate::{
    anchors::{self, Document, Range},
    db::Store,
    model::*,
};
use rusqlite::params;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const FORMAT: i64 = 1;
pub const BUDGET: i64 = 64 * 1024 * 1024;
pub struct Chunk {
    pub ordinal: usize,
    pub body: String,
    pub normalized: String,
    pub anchor: String,
    pub hash: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scalar_windows_overlap_and_hashes_are_deterministic() {
        let body="中😀e\u{301}".repeat(700);
        let document=Document {normalized:key(&body),body,locations:vec![],source:anchors::Source {
            file_id:"synthetic".into(),revision:"r1".into(),identity:"i1".into(),parser:crate::search::PARSER,
            projection:"extractedText".into(),body_hash:"fixture".into(),
        }};
        let chunks=split(&document).unwrap();
        assert_eq!(chunks.len(),4);
        let mut previous:Option<anchors::Anchor>=None;
        for c in chunks {
            let anchor:anchors::Anchor=serde_json::from_str(&c.anchor).unwrap();
            assert!(c.body.chars().count()<=800);
            document.validate(&anchor).unwrap();
            assert_eq!(c.hash,format!("{:x}",Sha256::digest(c.body.as_bytes())));
            if let Some(old)=previous {assert_eq!(old.range.end-anchor.range.start,100);}
            previous=Some(anchor);
        }
    }
}

// Structural locations are hard boundaries. Plain text uses paragraphs; short
// paragraphs can be smaller than the target. Long units use 800 / 100 overlap.
pub fn split(document: &Document) -> Result<Vec<Chunk>> {
    let offsets: Vec<usize> = document
        .body
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(document.body.len()))
        .collect();
    let length = offsets.len() - 1;
    let mut units = vec![];
    if document.locations.is_empty() {
        let mut start = 0;
        let chars: Vec<char> = document.body.chars().collect();
        for i in 0..length {
            if chars[i] == '\n' && (i + 1 == length || chars[i + 1] == '\n') {
                if start < i {
                    units.push(Range { start, end: i });
                }
                start = i + 1;
            }
        }
        if start < length {
            units.push(Range { start, end: length });
        }
    } else {
        for location in &document.locations {
            units.push(anchors::legacy_range(location, length)?);
        }
    }
    let mut chunks = vec![];
    for (unit_index, unit) in units.into_iter().enumerate() {
        let (unit_range, target) = if document.locations.is_empty() {
            (Range { start: 0, end: length }, anchors::Target::Text)
        } else {
            // units and locations retain identical order. Avoid searching all
            // cells for every chunk in a large spreadsheet.
            (unit, anchors::Target::from_legacy(&document.locations[unit_index])?)
        };
        let mut start = unit.start;
        while start < unit.end {
            let mut end = (start + 800).min(unit.end);
            // Prefer a sentence/line boundary in the final 200 characters.
            if end < unit.end {
                for i in (start + 600..end).rev() {
                    let c = document.body[offsets[i]..offsets[i + 1]]
                        .chars()
                        .next()
                        .unwrap();
                    if matches!(c, '\n' | '。' | '！' | '？' | '.' | '!' | '?') {
                        end = i + 1;
                        break;
                    }
                }
            }
            let range = Range { start, end };
            let body = document.body[offsets[start]..offsets[end]].to_string();
            if !body.trim().is_empty() {
                let anchor = serde_json::to_string(&anchors::Anchor {
                    version: 1,
                    source: document.source.clone(),
                    range,
                    unit_range,
                    quote: body.clone(),
                    target: target.clone(),
                    normalized_range: None,
                })
                .map_err(|e| err("INDEX_INVALID", e))?;
                chunks.push(Chunk {
                    ordinal: chunks.len(),
                    normalized: key(&body),
                    hash: format!("{:x}", Sha256::digest(body.as_bytes())),
                    body,
                    anchor,
                });
            }
            if end == unit.end {
                break;
            }
            start = end - 100;
        }
    }
    Ok(chunks)
}

pub fn attach(store: &Store) -> Result<()> {
    store.conn.execute_batch("CREATE TABLE IF NOT EXISTS search.chunk_control(id INTEGER PRIMARY KEY CHECK(id=1),format INTEGER NOT NULL,active INTEGER NOT NULL DEFAULT 0,building INTEGER NOT NULL DEFAULT 1,error TEXT NOT NULL DEFAULT '');
        
        CREATE TABLE IF NOT EXISTS search.chunks(generation INTEGER NOT NULL,file_id TEXT NOT NULL,revision TEXT NOT NULL,identity TEXT NOT NULL,parser_version INTEGER NOT NULL,ordinal INTEGER NOT NULL,anchor_json TEXT NOT NULL,body TEXT NOT NULL,body_key TEXT NOT NULL,body_hash TEXT NOT NULL,bytes INTEGER NOT NULL,UNIQUE(generation,file_id,ordinal));
        CREATE INDEX IF NOT EXISTS search.chunks_file ON chunks(generation,file_id);
        CREATE VIRTUAL TABLE IF NOT EXISTS search.chunk_fts USING fts5(body_key,tokenize='trigram');").map_err(sql_err)?;
    store.conn.execute("INSERT OR IGNORE INTO search.chunk_control(id,format) VALUES(1,?)",[FORMAT]).map_err(sql_err)?;
    Ok(())
}

impl Store {
    pub fn chunk_generation(&self) -> Result<i64> {
        self.conn
            .query_row(
                "SELECT building FROM search.chunk_control WHERE id=1",
                [],
                |r| r.get(0),
            )
            .map_err(sql_err)
    }
    // Called inside search_commit's savepoint; partial chunks can never escape.
    pub fn chunk_commit(&self, file: &FileRecord, document: &Document) -> Result<()> {
        let generation = self.chunk_generation()?;
        let chunks = split(document)?;
        let used: i64 = self.conn.query_row("SELECT coalesce(sum(bytes),0) FROM search.chunks WHERE NOT(generation=? AND file_id=?)", params![generation,file.id], |r|r.get(0)).map_err(sql_err)?;
        let bytes: i64 = chunks
            .iter()
            .map(|c| (c.body.len() + c.normalized.len() + c.anchor.len() + c.hash.len()) as i64)
            .sum();
        if used + bytes > BUDGET {
            return Err(err(
                "CHUNK_INDEX_FULL",
                "片段缓存达到 64 MiB，旧代次继续可用",
            ));
        }
        self.conn.execute("DELETE FROM search.chunk_fts WHERE rowid IN (SELECT rowid FROM search.chunks WHERE generation=? AND file_id=?)", params![generation,file.id]).map_err(sql_err)?;
        self.conn
            .execute(
                "DELETE FROM search.chunks WHERE generation=? AND file_id=?",
                params![generation, file.id],
            )
            .map_err(sql_err)?;
        for c in chunks {
            let bytes = (c.body.len() + c.normalized.len() + c.anchor.len() + c.hash.len()) as i64;
            self.conn.execute("INSERT INTO search.chunks(generation,file_id,revision,identity,parser_version,ordinal,anchor_json,body,body_key,body_hash,bytes) VALUES(?,?,?,?,?,?,?,?,?,?,?)",params![generation,file.id,file.revision,file.identity,crate::search::PARSER,c.ordinal as i64,c.anchor,c.body,c.normalized,c.hash,bytes]).map_err(sql_err)?;
            self.conn
                .execute(
                    "INSERT INTO search.chunk_fts(rowid,body_key) VALUES(?,?)",
                    params![self.conn.last_insert_rowid(), c.normalized],
                )
                .map_err(sql_err)?;
        }
        self.conn
            .execute(
                "UPDATE search.docs SET chunk_generation=? WHERE id=?",
                params![generation, file.id],
            )
            .map_err(sql_err)?;
        Ok(())
    }
    pub fn chunk_finish(&self) -> Result<()> {
        self.conn.execute_batch("SAVEPOINT chunk_finish;
            DELETE FROM search.chunk_fts WHERE rowid IN (SELECT c.rowid FROM search.chunks c WHERE NOT EXISTS(SELECT 1 FROM files f WHERE f.id=c.file_id AND f.removed_at IS NULL));
            DELETE FROM search.chunks WHERE NOT EXISTS(SELECT 1 FROM files f WHERE f.id=chunks.file_id AND f.removed_at IS NULL);
            UPDATE search.chunk_control SET active=building,error='' WHERE id=1 AND active<>building AND NOT EXISTS(SELECT 1 FROM search.docs d JOIN files f ON f.id=d.id WHERE f.removed_at IS NULL AND f.status='available' AND d.state='done' AND d.parser=3 AND d.revision=f.revision AND d.identity=f.identity AND d.path=f.path AND d.chunk_generation<>building);
            DELETE FROM search.chunk_fts WHERE rowid IN (SELECT rowid FROM search.chunks WHERE generation NOT IN(SELECT active FROM search.chunk_control UNION SELECT building FROM search.chunk_control));
            DELETE FROM search.chunks WHERE generation NOT IN(SELECT active FROM search.chunk_control UNION SELECT building FROM search.chunk_control);
            RELEASE chunk_finish;").map_err(sql_err)
    }
    pub fn chunk_status(&self) -> Result<Value> {
        self.conn.query_row("SELECT format,active,building,error,(SELECT count(*) FROM search.chunks WHERE generation=active),(SELECT coalesce(sum(bytes),0) FROM search.chunks) FROM search.chunk_control WHERE id=1", [], |r|Ok(json!({"format":r.get::<_,i64>(0)?,"activeGeneration":r.get::<_,i64>(1)?,"buildingGeneration":r.get::<_,i64>(2)?,"error":r.get::<_,String>(3)?,"activeChunks":r.get::<_,i64>(4)?,"textBytes":r.get::<_,i64>(5)?,"textBudget":BUDGET}))).map_err(sql_err)
    }
    pub fn chunk_evidence(&self, file: &FileRecord, terms: &[String]) -> Result<Vec<Value>> {
        let mut st = self.conn.prepare("SELECT c.ordinal,c.body,c.anchor_json,c.body_hash FROM search.chunks c JOIN search.chunk_control g ON c.generation=g.active WHERE c.file_id=? AND c.revision=? AND c.identity=? AND c.parser_version=? ORDER BY c.ordinal").map_err(sql_err)?;
        let rows = st
            .query_map(
                params![file.id, file.revision, file.identity, crate::search::PARSER],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                    ))
                },
            )
            .map_err(sql_err)?;
        let mut hits = vec![];
        for row in rows {
            let (ordinal, body, anchor, hash) = row.map_err(sql_err)?;
            let normalized = key(&body);
            let score = terms
                .iter()
                .filter(|t| normalized.contains(t.as_str()))
                .count();
            if score > 0 {
                hits.push((score,ordinal,json!({"ordinal":ordinal,"body":body,"anchor":serde_json::from_str::<Value>(&anchor).map_err(|e|err("INDEX_INVALID",e))?,"bodyHash":hash})));
            }
        }
        hits.sort_by_key(|(score, ordinal, _)| (std::cmp::Reverse(*score), *ordinal));
        // Overlap must not consume all three representative slots.
        let mut selected: Vec<Value> = vec![];
        for (_, _, hit) in hits {
            let a = &hit["anchor"]["range"];
            if selected.iter().any(|s| {
                let b = &s["anchor"]["range"];
                a["start"].as_u64().unwrap() < b["end"].as_u64().unwrap()
                    && b["start"].as_u64().unwrap() < a["end"].as_u64().unwrap()
            }) {
                continue;
            }
            selected.push(hit);
            if selected.len() == 3 {
                break;
            }
        }
        Ok(selected)
    }
}

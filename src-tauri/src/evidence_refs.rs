//! User-owned evidence survives cache eviction. Revisions are never silently rebound.
use crate::{anchors::Anchor, db::Store, model::*};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub const SCHEMA_VERSION: i64 = 10;
const DDL:&[(&str,&str)]=&[
 ("evidence_refs","CREATE TABLE evidence_refs(id TEXT PRIMARY KEY NOT NULL,project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,file_id TEXT REFERENCES files(id) ON DELETE SET NULL,body_json TEXT NOT NULL CHECK(json_valid(body_json) AND json_type(body_json)='object' AND length(CAST(body_json AS BLOB))<=65536),note TEXT NOT NULL CHECK(length(CAST(note AS BLOB))<=16384),state TEXT NOT NULL CHECK(state IN ('active','deleted')),version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version>0),created_at INTEGER NOT NULL,updated_at INTEGER NOT NULL)"),
 ("evidence_operations","CREATE TABLE evidence_operations(id TEXT PRIMARY KEY NOT NULL,ref_id TEXT NOT NULL REFERENCES evidence_refs(id) ON DELETE CASCADE,entity_version INTEGER NOT NULL CHECK(typeof(entity_version)='integer' AND entity_version>0),before_json TEXT NOT NULL CHECK(json_valid(before_json) AND length(CAST(before_json AS BLOB))<=65536),after_json TEXT NOT NULL CHECK(json_valid(after_json) AND json_type(after_json)='object' AND length(CAST(after_json AS BLOB))<=65536),created_at INTEGER NOT NULL,UNIQUE(ref_id,entity_version))"),
 ("operation_compensations","CREATE TABLE operation_compensations(source_id TEXT PRIMARY KEY NOT NULL,compensation_id TEXT NOT NULL UNIQUE,created_at INTEGER NOT NULL)"),
 ("evidence_project","CREATE INDEX evidence_project ON evidence_refs(project_id,state,created_at,id)")
];
pub fn migrate(conn: &Connection) -> Result<()> {
    let v: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if v >= 10 {
        return validate(conn);
    }
    if v != 9 {
        return Err(err("VERSION_UNSUPPORTED", "引用迁移需要 schema 9"));
    }
    crate::db::validate_database(conn)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    for (_, sql) in DDL {
        tx.execute_batch(sql).map_err(sql_err)?;
    }
    tx.execute("INSERT INTO schema_migrations VALUES(10,?)", [now()])
        .map_err(sql_err)?;
    tx.pragma_update(None, "user_version", 10)
        .map_err(sql_err)?;
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}
pub fn validate(conn: &Connection) -> Result<()> {
    for (name, sql) in DDL {
        let actual: Option<String> = conn
            .query_row("SELECT sql FROM sqlite_master WHERE name=?", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(*sql) {
            return Err(err("BACKUP_INVALID", format!("引用结构无效：{name}")));
        }
    }
    let mut stmt = conn
        .prepare("SELECT body_json FROM evidence_refs")
        .map_err(sql_err)?;
    for row in stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
    {
        let body: Body =
            serde_json::from_str(&row.map_err(sql_err)?).map_err(|e| err("BACKUP_INVALID", e))?;
        body.check()?;
    }
    Ok(())
}
pub fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    if conn
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(sql_err)?
        == 9
    {
        let folder = root.join("backups");
        std::fs::create_dir_all(&folder).map_err(|e| err("STORAGE_ERROR", e))?;
        let path = folder.join("before-evidence-schema-v9.sqlite");
        if !path.exists() {
            let temp =
                tempfile::NamedTempFile::new_in(&folder).map_err(|e| err("STORAGE_ERROR", e))?;
            let mut target = Connection::open(temp.path()).map_err(sql_err)?;
            rusqlite::backup::Backup::new(conn, &mut target)
                .map_err(sql_err)?
                .run_to_completion(64, std::time::Duration::from_millis(1), None)
                .map_err(sql_err)?;
            crate::db::validate_database(&target)?;
            target.close().map_err(|(_, e)| sql_err(e))?;
            temp.as_file()
                .sync_all()
                .map_err(|e| err("STORAGE_ERROR", e))?;
            temp.persist_noclobber(path)
                .map_err(|e| err("STORAGE_ERROR", e))?;
        }
    }
    migrate(conn)
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImageSource {
    pub file_id: String,
    pub revision: String,
    pub identity: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}
impl Rect {
    pub(crate) fn check(&self) -> Result<()> {
        let rect = self;
        if ![rect.x, rect.y, rect.width, rect.height]
            .iter()
            .all(|n| n.is_finite())
            || rect.x < 0.0
            || rect.y < 0.0
            || rect.width <= 0.0
            || rect.height <= 0.0
            || rect.x + rect.width > 1.00000001
            || rect.y + rect.height > 1.00000001
        {
            return Err(err("INVALID_INPUT", "图像区域需位于原图归一化范围内"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Body {
    Text { anchor: Anchor },
    Image { source: ImageSource, rect: Rect },
}
impl Body {
    pub(crate) fn check(&self) -> Result<()> {
        match self {
            Self::Text { anchor } => {
                if anchor.version != 1
                    || anchor.quote.is_empty()
                    || anchor.quote.chars().count() > 4096
                    || anchor.range.start >= anchor.range.end
                    || anchor.range.end - anchor.range.start != anchor.quote.chars().count()
                    || !anchor.unit_range.contains(anchor.range)
                {
                    return Err(err("INVALID_INPUT", "引用文本位置无效"));
                }
                anchor.target.validate()?;
            }
            Self::Image { rect, .. } => {
                rect.check()?;
            }
        }
        Ok(())
    }
    pub(crate) fn source(&self) -> (&str, &str, &str) {
        match self {
            Self::Text { anchor } => (
                &anchor.source.file_id,
                &anchor.source.revision,
                &anchor.source.identity,
            ),
            Self::Image { source, .. } => (&source.file_id, &source.revision, &source.identity),
        }
    }
}
fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    file_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    project_id: String,
    body: Body,
    #[serde(default)]
    note: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    id: String,
    expected_version: i64,
    note: String,
    state: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct List {
    project_id: String,
    #[serde(default)]
    offset: i64,
}
pub(crate) fn snapshot(conn: &Connection, id: &str) -> Result<Value> {
    conn.query_row("SELECT id,project_id,file_id,body_json,note,state,version,created_at,updated_at FROM evidence_refs WHERE id=?",[id],|r|{let b:String=r.get(3)?;Ok(json!({"id":r.get::<_,String>(0)?,"projectId":r.get::<_,String>(1)?,"fileId":r.get::<_,Option<String>>(2)?,"body":serde_json::from_str::<Value>(&b).unwrap_or(Value::Null),"note":r.get::<_,String>(4)?,"state":r.get::<_,String>(5)?,"version":r.get::<_,i64>(6)?,"createdAt":r.get::<_,i64>(7)?,"updatedAt":r.get::<_,i64>(8)?}))}).optional().map_err(sql_err)?.ok_or_else(||err("EVIDENCE_NOT_FOUND","引用已不存在"))
}
pub(crate) fn log(conn: &Connection, rid: &str, before: Value, after: &Value) -> Result<String> {
    let oid = id();
    conn.execute(
        "INSERT INTO evidence_operations VALUES(?,?,?,?,?,?)",
        params![
            oid,
            rid,
            after["version"].as_i64(),
            before.to_string(),
            after.to_string(),
            now()
        ],
    )
    .map_err(sql_err)?;
    Ok(oid)
}
impl Store {
    pub(crate) fn evidence_current(&self, body: &Body, resolve: bool) -> Result<()> {
        body.check()?;
        let (fid, revision, identity) = body.source();
        let f = self.file_metadata(fid)?;
        let live: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM files WHERE id=? AND removed_at IS NULL",
                [fid],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if live != 1 {
            return Err(err("ANCHOR_STALE", "来源已移除"));
        }
        if f.status != "available" || f.revision != revision || f.identity != identity {
            return Err(err("ANCHOR_STALE", "来源修订已变化，请重新选择"));
        }
        let live = crate::fsops::inspect(std::path::Path::new(&f.path))?;
        if live.revision != revision || live.identity != identity {
            return Err(err("ANCHOR_STALE", "原件已变化，请刷新资料"));
        }
        match body {
            Body::Text { anchor } if resolve => {
                self.anchor_document(&f)?.validate(anchor)?;
            }
            Body::Image { .. } if f.kind != "image" => {
                return Err(err("INVALID_INPUT", "区域引用只支持图片"))
            }
            _ => {}
        }
        Ok(())
    }
    pub fn evidence_read(&self, action: &str, v: &Value) -> Result<Value> {
        if action == "evidence.document" {
            let q: Document = parse(v)?;
            let f = self.file_metadata(&q.file_id)?;
            let source = ImageSource {
                file_id: f.id.clone(),
                revision: f.revision.clone(),
                identity: f.identity.clone(),
            };
            if f.kind == "image" {
                self.evidence_current(
                    &Body::Image {
                        source: source.clone(),
                        rect: Rect {
                            x: 0.,
                            y: 0.,
                            width: 1.,
                            height: 1.,
                        },
                    },
                    false,
                )?;
                return Ok(json!({"kind":"image","source":source}));
            }
            let doc = self.anchor_document(&f)?;
            return Ok(json!({"kind":"text","source":doc.source,"body":doc.body}));
        }
        let q: List = parse(v)?;
        if q.offset < 0 {
            return Err(err("INVALID_INPUT", "分页无效"));
        }
        crate::projects::project(&self.conn, &q.project_id)?;
        let mut stmt=self.conn.prepare("SELECT id FROM evidence_refs WHERE project_id=? AND state='active' ORDER BY created_at DESC,id LIMIT 50 OFFSET ?").map_err(sql_err)?;
        let ids = stmt
            .query_map(params![q.project_id, q.offset], |r| r.get::<_, String>(0))
            .map_err(sql_err)?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(sql_err)?;
        let mut refs = vec![];
        for id in ids {
            let mut item = snapshot(&self.conn, &id)?;
            let body: Body = parse(&item["body"])?;
            item["validity"] = json!(match self.evidence_current(&body, true) {
                Ok(()) => "current",
                Err(e) if e.starts_with("ANCHOR_STALE") => "needs_review",
                Err(_) => "unverifiable",
            });
            item["quoteHash"] = json!(format!(
                "{:x}",
                Sha256::digest(match &body {
                    Body::Text { anchor } => anchor.quote.as_bytes().to_vec(),
                    _ => serde_json::to_vec(&body).unwrap_or_default(),
                })
            ));
            refs.push(item);
        }
        let total: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM evidence_refs WHERE project_id=? AND state='active'",
                [q.project_id],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        Ok(json!({"refs":refs,"total":total}))
    }
    pub fn evidence_mutate(&mut self, action: &str, v: &Value) -> Result<Value> {
        if v.to_string().len() > 100_000 {
            return Err(err("INVALID_INPUT", "引用请求过大"));
        }
        if action == "evidence.create" {
            let q: Create = parse(v)?;
            if q.note.len() > 16384 || q.note.contains('\0') {
                return Err(err("INVALID_INPUT", "说明过长"));
            }
            self.evidence_current(&q.body, true)?;
            let (fid, rev, identity) = q.body.source();
            let tx = self
                .conn
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .map_err(sql_err)?;
            crate::projects::project(&tx, &q.project_id)?;
            let live:i64=tx.query_row("SELECT COUNT(*) FROM files WHERE id=? AND revision=? AND identity=? AND removed_at IS NULL",params![fid,rev,identity],|r|r.get(0)).map_err(sql_err)?;
            if live != 1 {
                return Err(err("ANCHOR_STALE", "来源已变化"));
            }
            let member: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM project_files WHERE project_id=? AND file_id=?",
                    params![q.project_id, fid],
                    |r| r.get(0),
                )
                .map_err(sql_err)?;
            if member != 1 {
                return Err(err("INVALID_INPUT", "请先将资料加入项目"));
            }
            let rid = id();
            let time = now();
            tx.execute(
                "INSERT INTO evidence_refs VALUES(?,?,?,?,?,'active',1,?,?)",
                params![
                    rid,
                    q.project_id,
                    fid,
                    serde_json::to_string(&q.body).map_err(|e| err("INVALID_INPUT", e))?,
                    q.note,
                    time,
                    time
                ],
            )
            .map_err(sql_err)?;
            let after = snapshot(&tx, &rid)?;
            let oid = log(&tx, &rid, Value::Null, &after)?;
            tx.commit().map_err(sql_err)?;
            return Ok(json!({"ref":after,"operationId":oid}));
        }
        let q: Update = parse(v)?;
        if q.note.len() > 16384
            || q.note.contains('\0')
            || !["active", "deleted"].contains(&q.state.as_str())
        {
            return Err(err("INVALID_INPUT", "引用说明或状态无效"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let before = snapshot(&tx, &q.id)?;
        if before["version"].as_i64() != Some(q.expected_version) {
            return Err(err("VERSION_CONFLICT", "引用已变化，请刷新后重试"));
        }
        tx.execute(
            "UPDATE evidence_refs SET note=?,state=?,version=version+1,updated_at=? WHERE id=?",
            params![q.note, q.state, now(), q.id],
        )
        .map_err(sql_err)?;
        let after = snapshot(&tx, &q.id)?;
        let oid = log(&tx, &q.id, before, &after)?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"ref":after,"operationId":oid}))
    }
}

#[cfg(test)]
#[path = "evidence_refs_tests.rs"]
mod tests;

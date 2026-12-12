//! Authoritative project membership. Projection work stays in the main-DB outbox.
use crate::{db::Store, model::*};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

pub const SCHEMA_VERSION: i64 = 8;
const DDL: &[(&str, &str)] = &[
    ("projects", "CREATE TABLE projects(id TEXT PRIMARY KEY NOT NULL CHECK(length(id) BETWEEN 1 AND 128),name TEXT NOT NULL CHECK(length(trim(name)) BETWEEN 1 AND 120 AND length(CAST(name AS BLOB))<=480),goal TEXT NOT NULL DEFAULT '' CHECK(length(CAST(goal AS BLOB))<=16384),state TEXT NOT NULL DEFAULT 'active' CHECK(state IN ('active','archived')),version INTEGER NOT NULL DEFAULT 1 CHECK(typeof(version)='integer' AND version>0),created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),updated_at INTEGER NOT NULL CHECK(typeof(updated_at)='integer' AND updated_at>=created_at))"),
    ("project_files", "CREATE TABLE project_files(project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,file_id TEXT NOT NULL REFERENCES files(id) ON DELETE CASCADE,intent TEXT NOT NULL DEFAULT '' CHECK(length(CAST(intent AS BLOB))<=16384),state TEXT NOT NULL DEFAULT 'reference' CHECK(state IN ('reference','considering','adopted','rejected','sleeping')),version INTEGER NOT NULL DEFAULT 1 CHECK(typeof(version)='integer' AND version>0),added_at INTEGER NOT NULL CHECK(typeof(added_at)='integer' AND added_at>=0),PRIMARY KEY(project_id,file_id))"),
    ("operation_log", "CREATE TABLE operation_log(id TEXT PRIMARY KEY NOT NULL,project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,entity_version INTEGER NOT NULL CHECK(typeof(entity_version)='integer' AND entity_version>0),kind TEXT NOT NULL CHECK(kind IN ('project.create','project.update','project.member.put','project.member.remove')),payload_json TEXT NOT NULL CHECK(json_valid(payload_json) AND json_type(payload_json)='object' AND length(CAST(payload_json AS BLOB))<=262144),created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),UNIQUE(project_id,entity_version))"),
    ("index_outbox", "CREATE TABLE index_outbox(entity_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,entity_version INTEGER NOT NULL CHECK(typeof(entity_version)='integer' AND entity_version>0),projection_kind TEXT NOT NULL CHECK(projection_kind='project_text'),state TEXT NOT NULL DEFAULT 'pending' CHECK(state IN ('pending','running','done','failed','cancelled')),attempts INTEGER NOT NULL DEFAULT 0 CHECK(typeof(attempts)='integer' AND attempts>=0),last_error TEXT NOT NULL DEFAULT '' CHECK(length(CAST(last_error AS BLOB))<=4096),created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),PRIMARY KEY(entity_id,entity_version,projection_kind))"),
    ("project_files_lookup", "CREATE INDEX project_files_lookup ON project_files(file_id,project_id)"),
    ("projects_order", "CREATE INDEX projects_order ON projects(state,id)"),
];

pub fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version >= SCHEMA_VERSION {
        return validate(conn);
    }
    if version != 7 {
        return Err(err("VERSION_UNSUPPORTED", "项目迁移需要 schema 7"));
    }
    crate::db::validate_database(conn)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    for (_, sql) in DDL {
        tx.execute_batch(sql).map_err(sql_err)?;
    }
    tx.execute(
        "INSERT INTO schema_migrations(version,applied_at) VALUES(8,?)",
        [now()],
    )
    .map_err(sql_err)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(sql_err)?;
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub fn validate(conn: &Connection) -> Result<()> {
    // Schema 8 has one canonical definition. A forged backup must not weaken its
    // CHECK/FK/uniqueness constraints and then accept invalid writes after restore.
    for (name, sql) in DDL {
        let actual: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name=? AND type IN ('table','index')",
                [name],
                |r| r.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(*sql) {
            return Err(err("BACKUP_INVALID", format!("项目表结构无效：{name}")));
        }
    }
    let mut stmt = conn
        .prepare("SELECT id,name,goal,state,version,created_at,updated_at FROM projects")
        .map_err(sql_err)?;
    for p in stmt.query_map([], project_row).map_err(sql_err)? {
        let p = p.map_err(sql_err)?;
        checked_text(p["name"].as_str().unwrap_or(""), 480, true)?;
        checked_text(p["goal"].as_str().unwrap_or(""), 16384, false)?;
    }
    let mut stmt = conn
        .prepare("SELECT intent FROM project_files")
        .map_err(sql_err)?;
    for text in stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
    {
        checked_text(&text.map_err(sql_err)?, 16384, false)?;
    }
    Ok(())
}

fn checked_text(text: &str, max: usize, name: bool) -> Result<()> {
    if text.len() > max
        || text.contains('\0')
        || (name
            && (text.trim().is_empty()
                || text.chars().count() > 120
                || text.chars().any(char::is_control)))
    {
        return Err(err(
            "INVALID_INPUT",
            "项目名称限 1～120 字，用途和目标各限 16 KiB",
        ));
    }
    Ok(())
}
fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))
}
fn project_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Value> {
    Ok(
        json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"goal":r.get::<_,String>(2)?,"state":r.get::<_,String>(3)?,"version":r.get::<_,i64>(4)?,"createdAt":r.get::<_,i64>(5)?,"updatedAt":r.get::<_,i64>(6)?}),
    )
}
pub(crate) fn project(conn: &Connection, id: &str) -> Result<Value> {
    conn.query_row(
        "SELECT id,name,goal,state,version,created_at,updated_at FROM projects WHERE id=?",
        [id],
        project_row,
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| err("PROJECT_NOT_FOUND", "项目已不存在"))
}
pub(crate) fn member(conn: &Connection, pid: &str, fid: &str) -> Result<Option<Value>> {
    conn.query_row("SELECT intent,state,version,added_at FROM project_files WHERE project_id=? AND file_id=?", params![pid,fid], |r| Ok(json!({"projectId":pid,"fileId":fid,"intent":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,"version":r.get::<_,i64>(2)?,"addedAt":r.get::<_,i64>(3)?}))).optional().map_err(sql_err)
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    offset: u32,
    #[serde(default = "page_limit")]
    limit: u32,
}
fn page_limit() -> u32 {
    100
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    name: String,
    #[serde(default)]
    goal: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    id: String,
    expected_version: i64,
    name: String,
    goal: String,
    state: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Put {
    project_id: String,
    file_id: String,
    expected_version: i64,
    expected_member_version: i64,
    intent: String,
    state: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Remove {
    project_id: String,
    file_id: String,
    expected_version: i64,
    expected_member_version: i64,
}
pub(crate) fn guard(conn: &Connection, pid: &str, version: i64) -> Result<Value> {
    let p = project(conn, pid)?;
    if version < 1 || version == i64::MAX || p["version"] != json!(version) {
        return Err(err("VERSION_CONFLICT", "项目已变化，请刷新后重试"));
    }
    Ok(p)
}
pub(crate) fn record(
    conn: &Connection,
    pid: &str,
    version: i64,
    kind: &str,
    before: Value,
    after: Value,
    time: i64,
) -> Result<()> {
    crate::memory_events::project_change(conn,pid,kind,&before,&after,time)?;
    conn.execute("INSERT INTO operation_log(id,project_id,entity_version,kind,payload_json,created_at) VALUES(?,?,?,?,?,?)",params![id(),pid,version,kind,json!({"format":1,"before":before,"after":after}).to_string(),time]).map_err(sql_err)?;
    conn.execute("INSERT INTO index_outbox(entity_id,entity_version,projection_kind,created_at) VALUES(?,?,'project_text',?)",params![pid,version,time]).map_err(sql_err)?;
    Ok(())
}
impl Store {
    pub fn projects_read(&self, action: &str, v: &Value) -> Result<Value> {
        // Keep project version, membership rows and total in one SQLite snapshot,
        // including when another process edits the same library.
        let snapshot = self.conn.unchecked_transaction().map_err(sql_err)?;
        let q: Page = parse(v)?;
        if !(1..=200).contains(&q.limit) {
            return Err(err("INVALID_INPUT", "每页需为 1～200 条"));
        }
        if action == "projects.list" {
            if q.id.is_some()
                || q.state
                    .as_deref()
                    .is_some_and(|s| !["active", "archived"].contains(&s))
            {
                return Err(err("INVALID_INPUT", "项目列表参数无效"));
            }
            let total: i64 = snapshot
                .query_row(
                    "SELECT COUNT(*) FROM projects WHERE (? IS NULL OR state=?)",
                    params![q.state, q.state],
                    |r| r.get(0),
                )
                .map_err(sql_err)?;
            let mut stmt=snapshot.prepare("SELECT id,name,goal,state,version,created_at,updated_at FROM projects WHERE (? IS NULL OR state=?) ORDER BY id LIMIT ? OFFSET ?").map_err(sql_err)?;
            let rows = stmt
                .query_map(params![q.state, q.state, q.limit, q.offset], project_row)
                .map_err(sql_err)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(sql_err)?;
            return Ok(json!({"projects":rows,"total":total,"offset":q.offset,"limit":q.limit}));
        }
        if q.state.is_some() {
            return Err(err("INVALID_INPUT", "项目详情不接受状态过滤"));
        }
        let pid = q.id.ok_or_else(|| err("INVALID_INPUT", "缺少项目 id"))?;
        let p = project(&snapshot, &pid)?;
        let total: i64 = snapshot
            .query_row(
                "SELECT COUNT(*) FROM project_files WHERE project_id=?",
                [&pid],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        let mut stmt=snapshot.prepare("SELECT pf.file_id,pf.intent,pf.state,pf.version,pf.added_at,f.name,f.status,f.removed_at,f.version FROM project_files pf JOIN files f ON f.id=pf.file_id WHERE pf.project_id=? ORDER BY pf.file_id LIMIT ? OFFSET ?").map_err(sql_err)?;
        let rows=stmt.query_map(params![pid,q.limit,q.offset],|r|Ok(json!({"projectId":pid,"fileId":r.get::<_,String>(0)?,"intent":r.get::<_,String>(1)?,"state":r.get::<_,String>(2)?,"version":r.get::<_,i64>(3)?,"addedAt":r.get::<_,i64>(4)?,"name":r.get::<_,String>(5)?,"fileStatus":r.get::<_,String>(6)?,"removed":r.get::<_,Option<i64>>(7)?.is_some(),"fileVersion":r.get::<_,i64>(8)?}))).map_err(sql_err)?.collect::<std::result::Result<Vec<_>,_>>().map_err(sql_err)?;
        Ok(json!({"project":p,"members":rows,"total":total,"offset":q.offset,"limit":q.limit}))
    }
    pub fn projects_mutate(&mut self, action: &str, v: &Value) -> Result<Value> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let time = now();
        let result = match action {
            "projects.create" => {
                let q: Create = parse(v)?;
                let name = q.name.trim();
                checked_text(name, 480, true)?;
                checked_text(&q.goal, 16384, false)?;
                let pid = id();
                tx.execute(
                    "INSERT INTO projects(id,name,goal,created_at,updated_at) VALUES(?,?,?,?,?)",
                    params![pid, name, q.goal, time, time],
                )
                .map_err(sql_err)?;
                let p = project(&tx, &pid)?;
                record(&tx, &pid, 1, "project.create", Value::Null, p.clone(), time)?;
                json!({"project":p})
            }
            "projects.update" => {
                let q: Update = parse(v)?;
                let before = guard(&tx, &q.id, q.expected_version)?;
                checked_text(q.name.trim(), 480, true)?;
                checked_text(&q.goal, 16384, false)?;
                if !["active", "archived"].contains(&q.state.as_str()) {
                    return Err(err("INVALID_INPUT", "项目状态无效"));
                }
                tx.execute("UPDATE projects SET name=?,goal=?,state=?,version=version+1,updated_at=max(updated_at,?) WHERE id=?",params![q.name.trim(),q.goal,q.state,time,q.id]).map_err(sql_err)?;
                let after = project(&tx, &q.id)?;
                record(
                    &tx,
                    &q.id,
                    q.expected_version + 1,
                    "project.update",
                    before,
                    after.clone(),
                    time,
                )?;
                json!({"project":after})
            }
            "projects.members.put" | "projects.members.remove" => {
                let (pid, fid, expected, mv, put) = if action == "projects.members.put" {
                    let q: Put = parse(v)?;
                    (
                        q.project_id.clone(),
                        q.file_id.clone(),
                        q.expected_version,
                        q.expected_member_version,
                        Some(q),
                    )
                } else {
                    let q: Remove = parse(v)?;
                    (
                        q.project_id,
                        q.file_id,
                        q.expected_version,
                        q.expected_member_version,
                        None,
                    )
                };
                guard(&tx, &pid, expected)?;
                let before = member(&tx, &pid, &fid)?;
                let actual = before
                    .as_ref()
                    .and_then(|m| m["version"].as_i64())
                    .unwrap_or(0);
                if actual != mv || mv < 0 || mv == i64::MAX || (put.is_none() && actual == 0) {
                    return Err(err("VERSION_CONFLICT", "项目成员已变化，请刷新后重试"));
                }
                if let Some(q) = put {
                    checked_text(&q.intent, 16384, false)?;
                    if ![
                        "reference",
                        "considering",
                        "adopted",
                        "rejected",
                        "sleeping",
                    ]
                    .contains(&q.state.as_str())
                    {
                        return Err(err("INVALID_INPUT", "成员状态无效"));
                    }
                    let live: i64 = tx
                        .query_row(
                            "SELECT COUNT(*) FROM files WHERE id=? AND removed_at IS NULL",
                            [&fid],
                            |r| r.get(0),
                        )
                        .map_err(sql_err)?;
                    if live != 1 {
                        return Err(err("FILE_NOT_FOUND", "资料已移除，无法添加或修改用途"));
                    }
                    tx.execute("INSERT INTO project_files(project_id,file_id,intent,state,added_at) VALUES(?,?,?,?,?) ON CONFLICT(project_id,file_id) DO UPDATE SET intent=excluded.intent,state=excluded.state,version=project_files.version+1",params![pid,fid,q.intent,q.state,time]).map_err(sql_err)?;
                } else {
                    tx.execute(
                        "DELETE FROM project_files WHERE project_id=? AND file_id=?",
                        params![pid, fid],
                    )
                    .map_err(sql_err)?;
                }
                tx.execute(
                    "UPDATE projects SET version=version+1,updated_at=max(updated_at,?) WHERE id=?",
                    params![time, pid],
                )
                .map_err(sql_err)?;
                let after = member(&tx, &pid, &fid)?;
                record(
                    &tx,
                    &pid,
                    expected + 1,
                    if action == "projects.members.put" {
                        "project.member.put"
                    } else {
                        "project.member.remove"
                    },
                    before.unwrap_or(Value::Null),
                    after.clone().unwrap_or(Value::Null),
                    time,
                )?;
                json!({"project":project(&tx,&pid)?,"member":after})
            }
            _ => return Err(err("UNKNOWN_ACTION", action)),
        };
        tx.commit().map_err(sql_err)?;
        Ok(result)
    }
}

#[cfg(test)]
#[path = "projects_tests.rs"]
mod tests;

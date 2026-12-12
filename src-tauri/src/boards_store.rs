//! Authoritative research boards; JSON is bounded card data, never an asset cache.
use crate::{
    boards::{self, Snapshot},
    db::Store,
    model::*,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
pub const SCHEMA_VERSION: i64 = 11;
const DDL:&[(&str,&str)]=&[
 ("boards","CREATE TABLE boards(id TEXT PRIMARY KEY NOT NULL,project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,title TEXT NOT NULL,version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version BETWEEN 1 AND 9007199254740991),created_at INTEGER NOT NULL,updated_at INTEGER NOT NULL)"),
 ("board_nodes","CREATE TABLE board_nodes(board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,id TEXT NOT NULL,version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version BETWEEN 1 AND 9007199254740991),data_json TEXT NOT NULL CHECK(json_valid(data_json) AND length(CAST(data_json AS BLOB))<=1048576),PRIMARY KEY(board_id,id))"),
 ("board_edges","CREATE TABLE board_edges(board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,id TEXT NOT NULL,version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version BETWEEN 1 AND 9007199254740991),data_json TEXT NOT NULL CHECK(json_valid(data_json) AND length(CAST(data_json AS BLOB))<=1048576),PRIMARY KEY(board_id,id))"),
 ("boards_project","CREATE INDEX boards_project ON boards(project_id,created_at,id)")
];
pub fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version >= SCHEMA_VERSION {
        return validate(conn);
    }
    if version != 10 {
        return Err(err("VERSION_UNSUPPORTED", "研究板迁移需要 schema 10"));
    }
    crate::db::validate_database(conn)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    for (_, sql) in DDL {
        tx.execute_batch(sql).map_err(sql_err)?;
    }
    tx.execute("INSERT INTO schema_migrations VALUES(11,?)", [now()])
        .map_err(sql_err)?;
    tx.pragma_update(None, "user_version", SCHEMA_VERSION)
        .map_err(sql_err)?;
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}
pub fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    if conn
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(sql_err)?
        == 10
    {
        let folder = root.join("backups");
        std::fs::create_dir_all(&folder).map_err(|e| err("STORAGE_ERROR", e))?;
        // Each attempt gets its own snapshot; an older file cannot suppress protection.
        let target = folder.join(format!("before-boards-schema-v10-{}.sqlite", id()));
        let temp = tempfile::NamedTempFile::new_in(&folder).map_err(|e| err("STORAGE_ERROR", e))?;
        let mut db = Connection::open(temp.path()).map_err(sql_err)?;
        rusqlite::backup::Backup::new(conn, &mut db)
            .map_err(sql_err)?
            .run_to_completion(64, std::time::Duration::from_millis(1), None)
            .map_err(sql_err)?;
        crate::db::validate_database(&db)?;
        db.close().map_err(|(_, e)| sql_err(e))?;
        temp.as_file()
            .sync_all()
            .map_err(|e| err("STORAGE_ERROR", e))?;
        temp.persist_noclobber(target)
            .map_err(|e| err("STORAGE_ERROR", e))?;
    }
    migrate(conn)
}
pub(crate) fn load(conn: &Connection, id: &str) -> Result<Snapshot> {
    let mut board = conn
        .query_row(
            "SELECT id,project_id,title,version FROM boards WHERE id=?",
            [id],
            |r| {
                Ok(Snapshot {
                    id: r.get(0)?,
                    project_id: r.get(1)?,
                    title: r.get(2)?,
                    version: r.get(3)?,
                    nodes: Default::default(),
                    edges: Default::default(),
                })
            },
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("BOARD_NOT_FOUND", "研究板不存在"))?;
    let mut total_bytes = 0usize;
    for (table, max) in [
        ("board_nodes", boards::MAX_NODES),
        ("board_edges", boards::MAX_EDGES),
    ] {
        let count: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE board_id=?"),
                [id],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if count > max as i64 {
            return Err(err("BACKUP_INVALID", "研究板记录超限"));
        }
        let mut stmt = conn
            .prepare(&format!(
                "SELECT id,version,data_json FROM {table} WHERE board_id=?"
            ))
            .map_err(sql_err)?;
        let rows = stmt
            .query_map([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(sql_err)?;
        for row in rows {
            let (key, version, data) = row.map_err(sql_err)?;
            total_bytes = total_bytes.saturating_add(data.len());
            if total_bytes > 1024 * 1024 {
                return Err(err("BACKUP_INVALID", "研究板记录超限"));
            }
            if table == "board_nodes" {
                let n: boards::Node =
                    serde_json::from_str(&data).map_err(|e| err("BACKUP_INVALID", e))?;
                if n.id != key || n.version != version {
                    return Err(err("BACKUP_INVALID", "卡片版本或标识不一致"));
                }
                board.nodes.insert(key, n);
            } else {
                let e: boards::Edge =
                    serde_json::from_str(&data).map_err(|e| err("BACKUP_INVALID", e))?;
                if e.id != key || e.version != version {
                    return Err(err("BACKUP_INVALID", "连线版本或标识不一致"));
                }
                board.edges.insert(key, e);
            }
        }
    }
    board.validate().map_err(|e| err("BACKUP_INVALID", e))?;
    for n in board.nodes.values() {
        if let boards::Content::Reference { reference_id } = &n.content {
            let project: Option<String> = conn
                .query_row(
                    "SELECT project_id FROM evidence_refs WHERE id=?",
                    [reference_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(sql_err)?;
            if project.is_some_and(|p| p != board.project_id) {
                return Err(err("BACKUP_INVALID", "研究板引用属于其他项目"));
            }
        }
    }
    Ok(board)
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
            return Err(err("BACKUP_INVALID", format!("研究板结构无效：{name}")));
        }
    }
    let overflow:i64=conn.query_row("SELECT COUNT(*) FROM (SELECT project_id FROM boards GROUP BY project_id HAVING count(*)>100)",[],|r|r.get(0)).map_err(sql_err)?;
    if overflow != 0 {
        return Err(err("BACKUP_INVALID", "项目研究板超过上限"));
    }
    let mut stmt = conn.prepare("SELECT id FROM boards").map_err(sql_err)?;
    for row in stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
    {
        load(conn, &row.map_err(sql_err)?)?;
    }
    Ok(())
}
fn parse<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    project_id: String,
    title: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Get {
    board_id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct List {
    project_id: String,
    #[serde(default)]
    offset: u32,
    #[serde(default = "page_size")]
    limit: u32,
}
fn page_size() -> u32 {
    50
}
impl Store {
    pub fn boards_read(&self, action: &str, value: &Value) -> Result<Value> {
        if action == "boards.exportPreview" {
            return serde_json::to_value(self.board_export_snapshot(&parse(value)?)?)
                .map_err(|e| err("BOARD_INVALID", e));
        }
        // One read transaction keeps header and card rows from different writers consistent.
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let result = match action {
            "boards.get" => {
                let q: Get = parse(value)?;
                json!({"board":load(&tx,&q.board_id)?})
            }
            "boards.list" => {
                let q: List = parse(value)?;
                if q.limit == 0 || q.limit > 100 {
                    return Err(err("INVALID_INPUT", "分页范围无效"));
                }
                crate::projects::project(&tx, &q.project_id)?;
                let total: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM boards WHERE project_id=?",
                        [&q.project_id],
                        |r| r.get(0),
                    )
                    .map_err(sql_err)?;
                let mut stmt=tx.prepare("SELECT id,title,version,created_at,updated_at FROM boards WHERE project_id=? ORDER BY created_at,id LIMIT ? OFFSET ?").map_err(sql_err)?;
                let rows=stmt.query_map(params![q.project_id,q.limit,q.offset],|r|Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"version":r.get::<_,u64>(2)?,"createdAt":r.get::<_,i64>(3)?,"updatedAt":r.get::<_,i64>(4)?}))).map_err(sql_err)?.collect::<rusqlite::Result<Vec<_>>>().map_err(sql_err)?;
                json!({"boards":rows,"total":total})
            }
            _ => return Err(err("INVALID_INPUT", "未知研究板读取操作")),
        };
        tx.commit().map_err(sql_err)?;
        Ok(result)
    }
    pub fn boards_mutate(&mut self, action: &str, value: &Value) -> Result<Value> {
        let input = serde_json::to_vec(value).map_err(|e| err("INVALID_INPUT", e))?;
        if input.len() > 1024 * 1024 {
            return Err(err("BOARD_INVALID", "变更请求超限"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let mut history_before = None;
        let after = match action {
            "boards.create" => {
                let q: Create = parse(value)?;
                crate::projects::project(&tx, &q.project_id)?;
                let count: i64 = tx
                    .query_row(
                        "SELECT COUNT(*) FROM boards WHERE project_id=?",
                        [&q.project_id],
                        |r| r.get(0),
                    )
                    .map_err(sql_err)?;
                if count >= 100 {
                    return Err(err("BOARD_LIMIT", "每个项目最多100个研究板"));
                }
                let b = Snapshot::empty(id(), q.project_id, q.title)?;
                let time = now();
                tx.execute(
                    "INSERT INTO boards VALUES(?,?,?,?,?,?)",
                    params![b.id, b.project_id, b.title, b.version, time, time],
                )
                .map_err(sql_err)?;
                b
            }
            "boards.apply" => {
                // Full request is parsed by the planner, including unknown-field rejection.
                let board_id = value
                    .get("boardId")
                    .and_then(Value::as_str)
                    .ok_or_else(|| err("INVALID_INPUT", "缺少研究板标识"))?;
                let before = load(&tx, board_id)?;
                let after = boards::plan(&before, &input, |project, reference| {
                    let r = crate::evidence_refs::snapshot(&tx, reference)?;
                    if r["projectId"] != project || r["state"] != "active" {
                        return Err(err("BOARD_SCOPE", "引用不在当前项目或已删除"));
                    }
                    Ok(())
                })?;
                persist(&tx, &before, &after)?;
                history_before = Some(before);
                after
            }
            _ => return Err(err("INVALID_INPUT", "未知研究板写入操作")),
        };
        let operation_id = crate::boards_history::append(
            &tx,
            if action == "boards.create" {
                "create"
            } else {
                "apply"
            },
            history_before.as_ref(),
            &after,
            None,
        )?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"board":after,"operationId":operation_id}))
    }
}

pub(crate) fn persist(conn: &Connection, before: &Snapshot, after: &Snapshot) -> Result<()> {
    // Save only changed entities. Board version guards the whole atomic batch.
    for (table, removed) in [
        (
            "board_edges",
            before
                .edges
                .keys()
                .filter(|id| !after.edges.contains_key(*id))
                .collect::<Vec<_>>(),
        ),
        (
            "board_nodes",
            before
                .nodes
                .keys()
                .filter(|id| !after.nodes.contains_key(*id))
                .collect::<Vec<_>>(),
        ),
    ] {
        for id in removed {
            conn.execute(
                &format!("DELETE FROM {table} WHERE board_id=? AND id=?"),
                params![before.id, id],
            )
            .map_err(sql_err)?;
        }
    }
    for (id, n) in &after.nodes {
        if before.nodes.get(id) != Some(n) {
            let data = serde_json::to_string(n).map_err(|e| err("BOARD_INVALID", e))?;
            conn.execute("INSERT INTO board_nodes VALUES(?,?,?,?) ON CONFLICT(board_id,id) DO UPDATE SET version=excluded.version,data_json=excluded.data_json",params![after.id,id,n.version,data]).map_err(sql_err)?;
        }
    }
    for (id, e) in &after.edges {
        if before.edges.get(id) != Some(e) {
            let data = serde_json::to_string(e).map_err(|e| err("BOARD_INVALID", e))?;
            conn.execute("INSERT INTO board_edges VALUES(?,?,?,?) ON CONFLICT(board_id,id) DO UPDATE SET version=excluded.version,data_json=excluded.data_json",params![after.id,id,e.version,data]).map_err(sql_err)?;
        }
    }
    let changed = conn
        .execute(
            "UPDATE boards SET title=?,version=?,updated_at=? WHERE id=? AND version=?",
            params![after.title, after.version, now(), after.id, before.version],
        )
        .map_err(sql_err)?;
    if changed != 1 {
        return Err(err("BOARD_CONFLICT", "研究板已变化"));
    }

    Ok(())
}

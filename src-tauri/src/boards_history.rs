//! Durable board compensation. History contains typed data, never executable SQL.
use crate::{boards::Snapshot, boards_store, db::Store, model::*};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
pub const SCHEMA_VERSION: i64 = 12;
const MAX_VERSION: u64 = 9_007_199_254_740_991;
const MAX_HISTORY_BYTES: i64 = 32 * 1024 * 1024;
const DDL:&[(&str,&str)]=&[
 ("board_operations","CREATE TABLE board_operations(id TEXT PRIMARY KEY NOT NULL,board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,entity_version INTEGER NOT NULL CHECK(typeof(entity_version)='integer' AND entity_version BETWEEN 1 AND 9007199254740991),kind TEXT NOT NULL CHECK(kind IN ('create','apply','undo')),before_json TEXT NOT NULL CHECK(json_valid(before_json) AND length(CAST(before_json AS BLOB))<=1048576),after_json TEXT NOT NULL CHECK(json_valid(after_json) AND length(CAST(after_json AS BLOB))<=1048576),source_id TEXT UNIQUE REFERENCES board_operations(id),created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),CHECK((kind='undo' AND source_id IS NOT NULL) OR (kind!='undo' AND source_id IS NULL)),UNIQUE(board_id,entity_version))")
];
pub fn migrate(conn: &Connection) -> Result<()> {
    let v: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if v >= SCHEMA_VERSION {
        return validate(conn);
    }
    if v != 11 {
        return Err(err("VERSION_UNSUPPORTED", "研究板历史迁移需要schema 11"));
    }
    crate::db::validate_database(conn)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    for (_, sql) in DDL {
        tx.execute_batch(sql).map_err(sql_err)?;
    }
    tx.execute("INSERT INTO schema_migrations VALUES(12,?)", [now()])
        .map_err(sql_err)?;
    tx.pragma_update(None, "user_version", 12)
        .map_err(sql_err)?;
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}
pub fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    if conn
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(sql_err)?
        == 11
    {
        crate::db::protect_schema_migration(conn, root, "before-board-history-schema-v11")?;
    }
    migrate(conn)
}
#[derive(Clone)]
struct Record {
    id: String,
    board_id: String,
    version: u64,
    kind: String,
    before: Option<Snapshot>,
    after: Snapshot,
    source: Option<String>,
    created: i64,
}
fn decode(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<(
    String,
    String,
    u64,
    String,
    String,
    String,
    Option<String>,
    i64,
)> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
    ))
}
const COLUMNS: &str = "id,board_id,entity_version,kind,before_json,after_json,source_id,created_at";
fn record(
    row: (
        String,
        String,
        u64,
        String,
        String,
        String,
        Option<String>,
        i64,
    ),
) -> Result<Record> {
    let (id, board_id, version, kind, b, a, source, created) = row;
    if b.len() > 1024 * 1024 || a.len() > 1024 * 1024 {
        return Err(err("BOARD_HISTORY_INVALID", "操作快照超限"));
    }
    let before: Option<Snapshot> =
        serde_json::from_str(&b).map_err(|e| err("BOARD_HISTORY_INVALID", e))?;
    let after: Snapshot = serde_json::from_str(&a).map_err(|e| err("BOARD_HISTORY_INVALID", e))?;
    after.validate()?;
    if id.is_empty()
        || id.len() > 128
        || after.id != board_id
        || after.version != version
        || created < 0
    {
        return Err(err("BOARD_HISTORY_INVALID", "操作标识或版本无效"));
    }
    match (kind.as_str(), &before, &source) {
        ("create", None, None)
            if version == 1 && after.nodes.is_empty() && after.edges.is_empty() => {}
        ("apply", Some(b), None) | ("undo", Some(b), Some(_)) => {
            b.validate()?;
            if b.id != board_id
                || b.project_id != after.project_id
                || b.version.checked_add(1) != Some(version)
            {
                return Err(err("BOARD_HISTORY_INVALID", "前后快照不连续"));
            }
        }
        _ => return Err(err("BOARD_HISTORY_INVALID", "操作类型无效")),
    }
    if kind == "apply" {
        let prior = before
            .as_ref()
            .ok_or_else(|| err("BOARD_HISTORY_INVALID", "缺少编辑前状态"))?;
        for (id, node) in &after.nodes {
            match prior.nodes.get(id) {
                None if node.version == 1 => {}
                Some(old) if node == old => {}
                Some(old)
                    if old.version.checked_add(1) == Some(node.version)
                        && std::mem::discriminant(&old.content)
                            == std::mem::discriminant(&node.content)
                        && !matches!((&old.content,&node.content),(crate::boards::Content::Reference{reference_id:a},crate::boards::Content::Reference{reference_id:b})if a!=b) =>
                    {}
                _ => return Err(err("BOARD_HISTORY_INVALID", "卡片历史版本或来源变化无效")),
            }
        }
        for (id, edge) in &after.edges {
            match prior.edges.get(id) {
                None if edge.version == 1 => {}
                Some(old) if edge == old || old.version.checked_add(1) == Some(edge.version) => {}
                _ => return Err(err("BOARD_HISTORY_INVALID", "连线历史版本变化无效")),
            }
        }
    }
    Ok(Record {
        id,
        board_id,
        version,
        kind,
        before,
        after,
        source,
        created,
    })
}
fn get(conn: &Connection, id: &str) -> Result<Record> {
    let row = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM board_operations WHERE id=?"),
            [id],
            decode,
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("BOARD_OPERATION_NOT_FOUND", "研究板操作不存在"))?;
    record(row)
}
fn usage(conn: &Connection, board: &str) -> Result<(i64, i64)> {
    conn.query_row("SELECT COUNT(*),coalesce(sum(length(CAST(before_json AS BLOB))+length(CAST(after_json AS BLOB))),0) FROM board_operations WHERE board_id=?",[board],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_err)
}
pub(crate) fn append(
    conn: &Connection,
    kind: &str,
    before: Option<&Snapshot>,
    after: &Snapshot,
    source: Option<&str>,
) -> Result<String> {
    let b = serde_json::to_string(&before).map_err(|e| err("BOARD_HISTORY_INVALID", e))?;
    let a = serde_json::to_string(after).map_err(|e| err("BOARD_HISTORY_INVALID", e))?;
    let (count, bytes) = usage(conn, &after.id)?;
    if count >= 1000 || bytes.saturating_add((b.len() + a.len()) as i64) > MAX_HISTORY_BYTES {
        return Err(err(
            "BOARD_HISTORY_LIMIT",
            "研究板操作记录已达容量上限，请保留完整备份",
        ));
    }
    let operation = id();
    let created = now();
    record((
        operation.clone(),
        after.id.clone(),
        after.version,
        kind.into(),
        b.clone(),
        a.clone(),
        source.map(str::to_owned),
        created,
    ))?;
    conn.execute(
        "INSERT INTO board_operations VALUES(?,?,?,?,?,?,?,?)",
        params![
            operation,
            after.id,
            after.version,
            kind,
            b,
            a,
            source,
            created
        ],
    )
    .map_err(sql_err)?;
    Ok(operation)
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
            return Err(err("BACKUP_INVALID", "研究板历史结构无效"));
        }
    }
    let mut boards = conn.prepare("SELECT id FROM boards").map_err(sql_err)?;
    for id in boards
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
    {
        let id = id.map_err(sql_err)?;
        validate_board(conn, &id)?;
    }
    Ok(())
}
fn validate_board(conn: &Connection, id: &str) -> Result<()> {
    let (count, bytes) = usage(conn, &id)?;
    if count > 1000 || bytes > MAX_HISTORY_BYTES {
        return Err(err("BACKUP_INVALID", "研究板历史超限"));
    }
    let current = boards_store::load(conn, &id)?;
    let mut previous: Option<Record> = None;
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {COLUMNS} FROM board_operations WHERE board_id=? ORDER BY entity_version"
        ))
        .map_err(sql_err)?;
    for row in stmt.query_map([&id], decode).map_err(sql_err)? {
        let r = record(row.map_err(sql_err)?)?;
        if r.after.project_id != current.project_id
            || previous
                .as_ref()
                .is_some_and(|p| r.before.as_ref() != Some(&p.after))
        {
            return Err(err("BACKUP_INVALID", "研究板历史链不一致"));
        }
        if let Some(source) = &r.source {
            let original = get(conn, source)?;
            if original.kind != "apply"
                || original.board_id != id
                || r.before.as_ref() != Some(&original.after)
            {
                return Err(err("BACKUP_INVALID", "研究板补偿来源无效"));
            }
            let expected = compensate(
                r.before
                    .as_ref()
                    .ok_or_else(|| err("BACKUP_INVALID", "补偿缺少前状态"))?,
                original
                    .before
                    .as_ref()
                    .ok_or_else(|| err("BACKUP_INVALID", "源操作缺少前状态"))?,
            )?;
            if expected != r.after {
                return Err(err("BACKUP_INVALID", "补偿结果与源操作不一致"));
            }
        }
        previous = Some(r);
    }
    if previous.is_some_and(|r| r.after != current) {
        return Err(err("BACKUP_INVALID", "研究板与最后操作不一致"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct History {
    board_id: String,
    #[serde(default)]
    offset: u32,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Operation {
    board_id: String,
    id: String,
    expected_version: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Detail {
    board_id: String,
    id: String,
}
fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))
}
fn can_undo(conn: &Connection, r: &Record, current: &Snapshot) -> Result<bool> {
    let used: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM board_operations WHERE source_id=?",
            [&r.id],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    Ok(r.kind == "apply" && r.after == *current && used == 0)
}
fn next(v: u64) -> Result<u64> {
    if v >= MAX_VERSION {
        return Err(err("BOARD_INVALID", "版本已达上限"));
    }
    Ok(v + 1)
}
fn compensate(current: &Snapshot, prior: &Snapshot) -> Result<Snapshot> {
    let mut after = prior.clone();
    after.version = next(current.version)?;
    for (id, n) in &mut after.nodes {
        if let Some(now) = current.nodes.get(id) {
            let mut desired = n.clone();
            desired.version = now.version;
            if desired == *now {
                *n = now.clone();
            } else {
                n.version = next(n.version.max(now.version))?;
            }
        } else {
            n.version = next(n.version)?;
        }
    }
    for (id, e) in &mut after.edges {
        if let Some(now) = current.edges.get(id) {
            let mut desired = e.clone();
            desired.version = now.version;
            if desired == *now {
                *e = now.clone();
            } else {
                e.version = next(e.version.max(now.version))?;
            }
        } else {
            e.version = next(e.version)?;
        }
    }
    after.validate()?;
    Ok(after)
}
impl Store {
    pub fn board_operations_read(&self, action: &str, value: &Value) -> Result<Value> {
        if !matches!(action, "boards.operations.list" | "boards.operations.get") {
            return Err(err("INVALID_INPUT", "未知研究板历史操作"));
        }
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let result = if action == "boards.operations.get" {
            let q: Detail = parse(value)?;
            let current = boards_store::load(&tx, &q.board_id)?;
            let r = get(&tx, &q.id)?;
            if r.board_id != q.board_id {
                return Err(err("BOARD_SCOPE", "操作不属于当前研究板"));
            }
            json!({"operation":{"id":r.id,"kind":r.kind,"version":r.version,"before":r.before,"after":r.after,"createdAt":r.created,"canUndo":can_undo(&tx,&r,&current)?}})
        } else {
            let q: History = parse(value)?;
            let current = boards_store::load(&tx, &q.board_id)?;
            let total: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM board_operations WHERE board_id=?",
                    [&q.board_id],
                    |r| r.get(0),
                )
                .map_err(sql_err)?;
            let mut stmt=tx.prepare(&format!("SELECT {COLUMNS} FROM board_operations WHERE board_id=? ORDER BY entity_version DESC LIMIT 50 OFFSET ?")).map_err(sql_err)?;
            let mut rows = vec![];
            for row in stmt
                .query_map(params![q.board_id, q.offset], decode)
                .map_err(sql_err)?
            {
                let r = record(row.map_err(sql_err)?)?;
                rows.push(json!({"id":r.id,"kind":r.kind,"version":r.version,"createdAt":r.created,"canUndo":can_undo(&tx,&r,&current)?}));
            }
            json!({"operations":rows,"total":total})
        };
        tx.commit().map_err(sql_err)?;
        Ok(result)
    }
    pub fn board_operation_undo(&mut self, value: &Value) -> Result<Value> {
        let q: Operation = parse(value)?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        validate_board(&tx, &q.board_id)?;
        let current = boards_store::load(&tx, &q.board_id)?;
        let r = get(&tx, &q.id)?;
        if r.board_id != q.board_id {
            return Err(err("BOARD_SCOPE", "操作不属于当前研究板"));
        }
        if current.version != q.expected_version || !can_undo(&tx, &r, &current)? {
            return Err(err(
                "BOARD_UNDO_CONFLICT",
                "此操作已撤回、不可撤回或存在后续修改",
            ));
        }
        let after = compensate(
            &current,
            r.before
                .as_ref()
                .ok_or_else(|| err("BOARD_HISTORY_INVALID", "操作没有前快照"))?,
        )?;
        // Restoring an old reference retains identity; if it still exists it must be in this project.
        for n in after.nodes.values() {
            if let crate::boards::Content::Reference { reference_id } = &n.content {
                let p: Option<String> = tx
                    .query_row(
                        "SELECT project_id FROM evidence_refs WHERE id=?",
                        [reference_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(sql_err)?;
                if p.is_some_and(|p| p != after.project_id) {
                    return Err(err("BOARD_SCOPE", "历史引用属于其他项目"));
                }
            }
        }
        boards_store::persist(&tx, &current, &after)?;
        let operation = append(&tx, "undo", Some(&current), &after, Some(&r.id))?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"board":after,"operationId":operation}))
    }
}

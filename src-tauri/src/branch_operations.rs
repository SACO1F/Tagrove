//! Transactional merge and compensation journal for scheme branches.
use super::{
    diff::{self, Object},
    merge::{self, Confirmation, Preview, Selection},
    storage, Branch, State,
};
use crate::{
    boards,
    db::{self, Store},
    model::{err, id, now, sql_err, Result},
    projects,
};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

pub(crate) const SCHEMA_VERSION: i64 = 21;
const MAX_HISTORY_BYTES: usize = 32 * 1024 * 1024;
const MAX_OPERATIONS: usize = 1000;
const DDL: &str = "CREATE TABLE branch_operations(id TEXT PRIMARY KEY NOT NULL,branch_id TEXT NOT NULL REFERENCES branches(id) ON DELETE CASCADE,entity_version INTEGER NOT NULL CHECK(typeof(entity_version)='integer' AND entity_version BETWEEN 2 AND 9007199254740991),source_branch_id TEXT REFERENCES branches(id) DEFERRABLE INITIALLY DEFERRED,merge_json TEXT CHECK(merge_json IS NULL OR (typeof(merge_json)='text' AND json_valid(merge_json) AND length(CAST(merge_json AS BLOB))<=2097152)),undo_of TEXT UNIQUE REFERENCES branch_operations(id) DEFERRABLE INITIALLY DEFERRED,before_json TEXT NOT NULL CHECK(typeof(before_json)='text' AND json_valid(before_json) AND length(CAST(before_json AS BLOB))<=2097152),after_json TEXT NOT NULL CHECK(typeof(after_json)='text' AND json_valid(after_json) AND length(CAST(after_json AS BLOB))<=2097152),created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),CHECK((source_branch_id IS NOT NULL AND source_branch_id!=branch_id AND merge_json IS NOT NULL AND undo_of IS NULL) OR (source_branch_id IS NULL AND merge_json IS NULL AND undo_of IS NOT NULL)),UNIQUE(branch_id,entity_version))";

pub(crate) fn migrate(conn: &Connection, protection_root: Option<&Path>) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    match version {
        storage::SCHEMA_VERSION => {
            db::validate_database(&tx)?;
            if let Some(root) = protection_root {
                db::protect_schema_migration_locked(
                    &tx,
                    root,
                    "before-branch-operations-schema-v20",
                )?;
            }
            tx.execute_batch(DDL).map_err(sql_err)?;
            tx.execute(
                "INSERT INTO schema_migrations VALUES(?,?)",
                params![SCHEMA_VERSION, now()],
            )
            .map_err(sql_err)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(sql_err)?;
        }
        SCHEMA_VERSION.. => {}
        _ => return Err(err("VERSION_UNSUPPORTED", "方案合并迁移需要 schema 20")),
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

fn invalid(message: impl std::fmt::Display) -> String {
    err("BACKUP_INVALID", message)
}

fn actual_ddl(conn: &Connection) -> Result<Option<String>> {
    conn.query_row(
        "SELECT sql FROM sqlite_master WHERE name='branch_operations'",
        [],
        |r| r.get(0),
    )
    .optional()
    .map_err(sql_err)
}

pub(crate) fn validate_legacy(conn: &Connection) -> Result<()> {
    if actual_ddl(conn)?.is_some() {
        return Err(invalid("方案操作结构与声明版本不一致"));
    }
    Ok(())
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MergeData {
    source_version: u64,
    fingerprint: String,
    selection: Selection,
}

#[derive(Debug)]
enum Action {
    Merge { source: String, data: MergeData },
    Undo { operation: String },
}

struct RawOperation {
    id: String,
    branch: String,
    version: u64,
    source: Option<String>,
    merge_json: Option<String>,
    undo_of: Option<String>,
    before: Option<String>,
    after: Option<String>,
}

const COLUMNS: &str = "id,branch_id,entity_version,source_branch_id,CASE WHEN length(CAST(merge_json AS BLOB))<=2097152 THEN merge_json END,undo_of,CASE WHEN length(CAST(before_json AS BLOB))<=2097152 THEN before_json END,CASE WHEN length(CAST(after_json AS BLOB))<=2097152 THEN after_json END";

fn read(row: &Row<'_>) -> rusqlite::Result<RawOperation> {
    Ok(RawOperation {
        id: row.get(0)?,
        branch: row.get(1)?,
        version: row.get(2)?,
        source: row.get(3)?,
        merge_json: row.get(4)?,
        undo_of: row.get(5)?,
        before: row.get(6)?,
        after: row.get(7)?,
    })
}

struct Record {
    branch: String,
    version: u64,
    action: Action,
    before: Arc<State>,
    after: Arc<State>,
}

fn fingerprint_is_valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn branch_scope(conn: &Connection, id: &str) -> Result<(String, String, u64)> {
    conn.query_row(
        "SELECT project_id,board_id,version FROM branches WHERE id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
    .map_err(sql_err)?
    .ok_or_else(|| invalid("方案操作的分支不存在"))
}

fn decode(conn: &Connection, raw: RawOperation) -> Result<Record> {
    boards::id(&raw.id).map_err(invalid)?;
    boards::version(raw.version).map_err(invalid)?;
    let (project, board, head_version) = branch_scope(conn, &raw.branch)?;
    if raw.version <= 1 || raw.version > head_version {
        return Err(invalid("方案操作版本超出分支历史"));
    }
    let action = match (raw.source, raw.merge_json, raw.undo_of) {
        (Some(source), Some(json), None) if source != raw.branch => {
            let data: MergeData = serde_json::from_str(&json).map_err(invalid)?;
            data.selection.validate().map_err(invalid)?;
            boards::version(data.source_version).map_err(invalid)?;
            let (source_project, source_board, source_version) = branch_scope(conn, &source)?;
            if source_project != project
                || source_board != board
                || source_version < data.source_version
                || !fingerprint_is_valid(&data.fingerprint)
                || serde_json::to_string(&data).map_err(invalid)? != json
            {
                return Err(invalid("方案合并来源或记录无效"));
            }
            Action::Merge { source, data }
        }
        (None, None, Some(operation)) => Action::Undo { operation },
        _ => return Err(invalid("方案操作种类无效")),
    };
    if raw.version == head_version {
        let current: bool = conn
            .query_row(
                "SELECT state_json=? FROM branches WHERE id=?",
                params![raw.after, raw.branch],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if !current {
            return Err(invalid("当前方案与最新操作不一致"));
        }
    }
    let before = storage::decode(conn, raw.before, &project, &board)?;
    let after = storage::decode(conn, raw.after, &project, &board)?;
    let changes = diff::changed_objects(&before, &after);
    let board_changed = changes.iter().any(|object| {
        matches!(
            object,
            Object::BoardTitle | Object::Node(_) | Object::Edge(_)
        )
    });
    if changes.is_empty() || after.board.version != before.board.version + u64::from(board_changed)
    {
        return Err(invalid("方案操作变化或研究板版本无效"));
    }
    if let Action::Merge { data, .. } = &action {
        if data.selection.objects() != changes {
            return Err(invalid("合并选择与实际变化不一致"));
        }
        for id in &data.selection.ungroup {
            let valid = before
                .board
                .nodes
                .get(id)
                .zip(after.board.nodes.get(id))
                .is_some_and(|(old, new)| {
                    let mut expected = old.clone();
                    expected.parent_id = None;
                    expected.version = new.version;
                    old.parent_id
                        .as_ref()
                        .is_some_and(|id| !after.board.nodes.contains_key(id))
                        && expected == *new
                });
            if !valid {
                return Err(invalid("合并解组记录无效"));
            }
        }
    }
    Ok(Record {
        branch: raw.branch,
        version: raw.version,
        action,
        before,
        after,
    })
}

fn get(conn: &Connection, operation: &str) -> Result<Record> {
    let row = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM branch_operations WHERE id=?"),
            [operation],
            read,
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("BRANCH_OPERATION_NOT_FOUND", "方案操作不存在"))?;
    decode(conn, row)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    let registered: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?)",
            [SCHEMA_VERSION],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if actual_ddl(conn)?.as_deref() != Some(DDL) || !registered {
        return Err(invalid("方案操作结构无效"));
    }
    let overflow: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM branch_operations GROUP BY branch_id HAVING count(*)>? OR sum(length(CAST(before_json AS BLOB))+length(CAST(after_json AS BLOB))+coalesce(length(CAST(merge_json AS BLOB)),0))>?)",
        params![MAX_OPERATIONS, MAX_HISTORY_BYTES], |r| r.get(0),
    ).map_err(sql_err)?;
    if overflow {
        return Err(invalid("方案操作历史超限"));
    }
    let mut stmt = conn
        .prepare(&format!("SELECT {COLUMNS} FROM branch_operations"))
        .map_err(sql_err)?;
    for row in stmt.query_map([], read).map_err(sql_err)? {
        let record = decode(conn, row.map_err(sql_err)?)?;
        if let Action::Undo { operation } = &record.action {
            let original = get(conn, operation).map_err(invalid)?;
            if !matches!(original.action, Action::Merge { .. })
                || original.branch != record.branch
                || original.version + 1 != record.version
                || original.after != record.before
                || merge::rebase(&record.before, (*original.before).clone()).map_err(invalid)?
                    != *record.after
            {
                return Err(invalid("方案撤回和原合并记录不一致"));
            }
        }
    }
    Ok(())
}

fn append(
    tx: &Transaction<'_>,
    before: &Branch,
    after: &Branch,
    action: &Action,
) -> Result<String> {
    let (source, merge_json, undo_of) = match action {
        Action::Merge { source, data } => (
            Some(source),
            Some(serde_json::to_string(data).map_err(invalid)?),
            None,
        ),
        Action::Undo { operation } => (None, None, Some(operation)),
    };
    let old = storage::encode(before.state())?;
    let new = storage::encode(after.state())?;
    let (count, bytes): (usize, usize) = tx.query_row(
        "SELECT count(*),coalesce(sum(length(CAST(before_json AS BLOB))+length(CAST(after_json AS BLOB))+coalesce(length(CAST(merge_json AS BLOB)),0)),0) FROM branch_operations WHERE branch_id=?",
        [before.id()], |r| Ok((r.get(0)?, r.get(1)?)),
    ).map_err(sql_err)?;
    let (extra_count, extra_bytes) = if merge_json.is_some() {
        (1, super::MAX_SNAPSHOT_BYTES * 2)
    } else {
        (0, 0)
    };
    let merge_bytes = merge_json.as_ref().map_or(0, String::len);
    if count + 1 + extra_count > MAX_OPERATIONS
        || merge_bytes > super::MAX_SNAPSHOT_BYTES
        || bytes + old.len() + new.len() + merge_bytes + extra_bytes > MAX_HISTORY_BYTES
    {
        return Err(err("BRANCH_HISTORY_LIMIT", "方案操作历史已到容量上限"));
    }
    let operation = id();
    tx.execute("INSERT INTO branch_operations (id,branch_id,entity_version,source_branch_id,merge_json,undo_of,before_json,after_json,created_at) VALUES(?,?,?,?,?,?,?,?,?)",
        params![operation, after.id(), after.version(), source, merge_json, undo_of, old, new, now()]).map_err(sql_err)?;
    Ok(operation)
}

#[derive(Debug)]
pub(crate) struct Applied {
    pub branch: Branch,
    pub operation_id: String,
}

fn preview_conflict() -> String {
    err(
        "BRANCH_MERGE_CONFLICT",
        "方案状态或合并选择已变化，请重新预览",
    )
}

impl Store {
    pub(crate) fn preview_branch_merge(
        &self,
        source: &str,
        target: &str,
        selection: &Selection,
    ) -> Result<Preview> {
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let source = storage::load(&tx, source)?;
        let target = storage::load(&tx, target)?;
        storage::require_active(&projects::project(&tx, &target.state().board.project_id)?)?;
        let (preview, _) = merge::plan(&source, &target, selection)?;
        tx.commit().map_err(sql_err)?;
        Ok(preview)
    }

    pub(crate) fn commit_branch_merge(
        &mut self,
        source: &str,
        target: &str,
        selection: &Selection,
        expected: &Confirmation,
    ) -> Result<Applied> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let source = storage::load(&tx, source)?;
        let target = storage::load(&tx, target)?;
        if (source.version(), target.version())
            != (expected.source_version, expected.target_version)
        {
            return Err(preview_conflict());
        }
        storage::require_active(&projects::project(&tx, &target.state().board.project_id)?)?;
        let (preview, after) = merge::plan(&source, &target, selection)?;
        let after = after
            .filter(|_| preview.confirmation.as_ref() == Some(expected))
            .ok_or_else(preview_conflict)?;
        let action = Action::Merge {
            source: source.id().into(),
            data: MergeData {
                source_version: source.version(),
                fingerprint: expected.fingerprint.clone(),
                selection: selection.clone(),
            },
        };
        storage::save_head(&tx, &target, &after)?;
        let operation_id = append(&tx, &target, &after, &action)?;
        tx.commit().map_err(sql_err)?;
        Ok(Applied {
            branch: after,
            operation_id,
        })
    }

    pub(crate) fn undo_branch_merge(
        &mut self,
        branch: &str,
        expected_version: u64,
        operation: &str,
    ) -> Result<Applied> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let current = storage::load(&tx, branch)?;
        storage::require_active(&projects::project(&tx, &current.state().board.project_id)?)?;
        merge::require_editable(&current)?;
        let record = get(&tx, operation)?;
        if record.branch != branch {
            return Err(err("BRANCH_SCOPE", "操作不属于当前方案分支"));
        }
        if !matches!(record.action, Action::Merge { .. })
            || current.version() != expected_version
            || record.version != expected_version
            || *record.after != *current.state()
        {
            return Err(err(
                "BRANCH_UNDO_CONFLICT",
                "合并已撤回、不可撤回或目标已有后续编辑",
            ));
        }
        let after = merge::next_head(
            &current,
            merge::rebase(current.state(), (*record.before).clone())?,
        )?;
        storage::save_head(&tx, &current, &after)?;
        let operation_id = append(
            &tx,
            &current,
            &after,
            &Action::Undo {
                operation: operation.into(),
            },
        )?;
        tx.commit().map_err(sql_err)?;
        Ok(Applied {
            branch: after,
            operation_id,
        })
    }
}

#[cfg(test)]
pub(super) fn drop_schema(conn: &Connection) {
    crate::methods::storage::drop_schema(conn);
    conn.execute_batch(
        "DROP TABLE IF EXISTS branch_operations; DELETE FROM schema_migrations WHERE version=21;",
    )
    .unwrap();
}

#[cfg(test)]
#[path = "branch_merge_tests.rs"]
mod tests;

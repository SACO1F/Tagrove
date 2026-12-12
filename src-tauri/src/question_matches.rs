//! Coalesced local change journal and durable handoff for the question matcher.
use crate::{
    db::Store,
    model::{err, now, sql_err, Result},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub(crate) const SCHEMA_VERSION: i64 = 14;
const DDL: &[(&str, &str)] = &[
    ("question_changes", "CREATE TABLE question_changes(
        generation INTEGER PRIMARY KEY AUTOINCREMENT CHECK(generation>0),
        file_id TEXT NOT NULL,
        project_id TEXT NOT NULL,
        UNIQUE(file_id,project_id)
    )"),
    ("question_progress", "CREATE TABLE question_progress(
        question_id TEXT PRIMARY KEY NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
        generation INTEGER NOT NULL CHECK(typeof(generation)='integer' AND generation>=0)
    )"),
    ("question_candidates", "CREATE TABLE question_candidates(
        question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
        file_id TEXT NOT NULL,
        generation INTEGER NOT NULL CHECK(typeof(generation)='integer' AND generation>0),
        PRIMARY KEY(question_id,file_id)
    )"),
    ("question_file_insert", "CREATE TRIGGER question_file_insert AFTER INSERT ON files
        WHEN NEW.removed_at IS NULL BEGIN
            INSERT INTO question_changes(file_id,project_id) VALUES(NEW.id,'')
            ON CONFLICT(file_id,project_id) DO UPDATE SET generation=excluded.generation;
        END"),
    ("question_file_update", "CREATE TRIGGER question_file_update AFTER UPDATE OF revision,identity,status,removed_at ON files
        WHEN (OLD.removed_at IS NULL OR NEW.removed_at IS NULL) AND (
            OLD.revision IS NOT NEW.revision OR OLD.identity IS NOT NEW.identity OR OLD.status IS NOT NEW.status
            OR (OLD.removed_at IS NULL) != (NEW.removed_at IS NULL)
        ) BEGIN
            INSERT INTO question_changes(file_id,project_id) VALUES(NEW.id,'')
            ON CONFLICT(file_id,project_id) DO UPDATE SET generation=excluded.generation;
        END"),
    ("question_file_delete", "CREATE TRIGGER question_file_delete AFTER DELETE ON files
        WHEN OLD.removed_at IS NULL BEGIN
            INSERT INTO question_changes(file_id,project_id) VALUES(OLD.id,'')
            ON CONFLICT(file_id,project_id) DO UPDATE SET generation=excluded.generation;
        END"),
    ("question_member_insert", "CREATE TRIGGER question_member_insert AFTER INSERT ON project_files BEGIN
        INSERT INTO question_changes(file_id,project_id) VALUES(NEW.file_id,NEW.project_id)
            ON CONFLICT(file_id,project_id) DO UPDATE SET generation=excluded.generation;
    END"),
    ("question_member_delete", "CREATE TRIGGER question_member_delete AFTER DELETE ON project_files BEGIN
        INSERT INTO question_changes(file_id,project_id) VALUES(OLD.file_id,OLD.project_id)
            ON CONFLICT(file_id,project_id) DO UPDATE SET generation=excluded.generation;
    END"),
    ("question_progress_insert", "CREATE TRIGGER question_progress_insert AFTER INSERT ON questions BEGIN
        INSERT INTO question_progress(question_id,generation)
        SELECT NEW.id,coalesce(max(generation),0) FROM question_changes;
    END"),
    ("question_progress_reset", "CREATE TRIGGER question_progress_reset AFTER UPDATE OF text,project_id ON questions
        WHEN OLD.text IS NOT NEW.text OR OLD.project_id IS NOT NEW.project_id BEGIN
            DELETE FROM question_candidates WHERE question_id=NEW.id;
            UPDATE question_progress SET generation=(SELECT coalesce(max(generation),0) FROM question_changes)
            WHERE question_id=NEW.id;
        END"),
];

pub(crate) fn is_managed_trigger(name: &str, sql: &str) -> bool {
    DDL.iter().any(|(expected_name, expected_sql)| {
        expected_sql.starts_with("CREATE TRIGGER") && name == *expected_name && sql == *expected_sql
    })
}

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_err)?;
    if version == crate::questions::SCHEMA_VERSION {
        crate::db::protect_schema_migration(conn, root, "before-question-matches-schema-v13")?;
    }
    migrate(conn)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_err)?;
    if version == crate::questions::SCHEMA_VERSION {
        crate::db::validate_database(&tx)?;
        for (_, sql) in DDL {
            tx.execute_batch(sql).map_err(sql_err)?;
        }
        tx.execute(
            "INSERT INTO question_progress SELECT id,0 FROM questions",
            [],
        )
        .map_err(sql_err)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(?,?)",
            params![SCHEMA_VERSION, now()],
        )
        .map_err(sql_err)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(sql_err)?;
    } else if version < SCHEMA_VERSION {
        return Err(err("VERSION_UNSUPPORTED", "长期问题检查迁移需要 schema 13"));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    for (name, sql) in DDL {
        let actual: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE name=?",
                [name],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(*sql) {
            return Err(err(
                "BACKUP_INVALID",
                format!("长期问题检查结构无效：{name}"),
            ));
        }
    }
    let invalid: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions q LEFT JOIN question_progress p ON p.question_id=q.id WHERE p.question_id IS NULL)
             OR EXISTS(SELECT 1 FROM question_progress WHERE generation>(SELECT coalesce(max(generation),0) FROM question_changes))
             OR EXISTS(SELECT 1 FROM question_candidates c LEFT JOIN question_progress p ON p.question_id=c.question_id
                       WHERE p.question_id IS NULL OR c.generation>p.generation)",
        [], |row| row.get(0),
    ).map_err(sql_err)?;
    if invalid {
        return Err(err("BACKUP_INVALID", "长期问题检查游标或候选记录无效"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Stage {
    id: String,
    expected_version: i64,
}

const BATCH_SIZE: usize = 100;

impl Store {
    pub(crate) fn questions_stage(&mut self, value: &Value) -> Result<Value> {
        let request: Stage =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let (version, state, project, cursor): (i64, String, Option<String>, i64) = tx.query_row(
            "SELECT q.version,q.state,q.project_id,p.generation FROM questions q JOIN question_progress p ON p.question_id=q.id WHERE q.id=?",
            [&request.id], |row| Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?)),
        ).optional().map_err(sql_err)?.ok_or_else(|| err("QUESTION_NOT_FOUND", "长期问题已不存在"))?;
        if version != request.expected_version {
            return Err(err("VERSION_CONFLICT", "长期问题已变化，请刷新后重试"));
        }
        if state == "paused" {
            return Ok(
                json!({"status":"paused","generation":cursor,"stagedCount":0,"hasMore":false}),
            );
        }
        let watermark: i64 = tx
            .query_row(
                "SELECT coalesce(max(generation),0) FROM question_changes",
                [],
                |row| row.get(0),
            )
            .map_err(sql_err)?;
        let rows = {
            let mut statement = tx.prepare(
                "SELECT c.generation,c.file_id,
                     ((?2 IS NULL AND c.project_id='') OR c.project_id=?2 OR
                      (c.project_id='' AND EXISTS(SELECT 1 FROM project_files p WHERE p.project_id=?2 AND p.file_id=c.file_id))) IS TRUE
                 FROM question_changes c WHERE c.generation>?1 ORDER BY c.generation LIMIT ?3",
            ).map_err(sql_err)?;
            let rows = statement
                .query_map(params![cursor, project, BATCH_SIZE + 1], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                })
                .map_err(sql_err)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(sql_err)?
        };
        let has_more = rows.len() > BATCH_SIZE;
        let generation = if has_more {
            rows[BATCH_SIZE - 1].0
        } else {
            watermark
        };
        let candidates: BTreeMap<_, _> = rows
            .into_iter()
            .take(BATCH_SIZE)
            .filter(|(_, _, relevant)| *relevant)
            .map(|(generation, file, _)| (file, generation))
            .collect();
        {
            let mut insert = tx
                .prepare(
                    "INSERT INTO question_candidates(question_id,file_id,generation) VALUES(?,?,?)
                 ON CONFLICT(question_id,file_id) DO UPDATE SET generation=excluded.generation
                 WHERE question_candidates.generation<excluded.generation",
                )
                .map_err(sql_err)?;
            for (file, change) in &candidates {
                insert
                    .execute(params![request.id, file, change])
                    .map_err(sql_err)?;
            }
        }
        if generation != cursor {
            tx.execute(
                "UPDATE question_progress SET generation=? WHERE question_id=?",
                params![generation, request.id],
            )
            .map_err(sql_err)?;
        }
        tx.commit().map_err(sql_err)?;
        Ok(
            json!({"status":"active","generation":generation,"stagedCount":candidates.len(),"hasMore":has_more}),
        )
    }
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    crate::question_findings::drop_schema(conn);
    for (name, sql) in DDL.iter().rev() {
        let kind = if sql.starts_with("CREATE TRIGGER") {
            "TRIGGER"
        } else {
            "TABLE"
        };
        conn.execute_batch(&format!("DROP {kind} {name}")).unwrap();
    }
    conn.execute(
        "DELETE FROM schema_migrations WHERE version=?",
        [SCHEMA_VERSION],
    )
    .unwrap();
}

#[cfg(test)]
#[path = "question_matches_tests.rs"]
mod tests;

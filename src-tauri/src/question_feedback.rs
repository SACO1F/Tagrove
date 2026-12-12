//! Explicit user judgments about exact content within one saved question.
use crate::{
    db::Store,
    model::{err, now, sql_err, Result},
    question_schedule, questions,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) const SCHEMA_VERSION: i64 = 17;
const TABLE: &str = "CREATE TABLE question_feedback(
    question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
    digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
    decision TEXT NOT NULL CHECK(decision IN ('accepted','rejected')),
    PRIMARY KEY(question_id,digest)
)";
const RESET: &str =
    "CREATE TRIGGER question_feedback_reset AFTER UPDATE OF text,project_id ON questions
    WHEN OLD.text IS NOT NEW.text OR OLD.project_id IS NOT NEW.project_id BEGIN
        DELETE FROM question_feedback WHERE question_id=NEW.id;
    END";

pub(crate) fn is_managed_trigger(name: &str, sql: &str) -> bool {
    name == "question_feedback_reset" && sql == RESET
}

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == question_schedule::SCHEMA_VERSION {
        crate::db::protect_schema_migration(conn, root, "before-question-feedback-schema-v16")?;
    }
    migrate(conn)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == question_schedule::SCHEMA_VERSION {
        crate::db::validate_database(&tx)?;
        tx.execute_batch(TABLE).map_err(sql_err)?;
        tx.execute_batch(RESET).map_err(sql_err)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(?,?)",
            params![SCHEMA_VERSION, now()],
        )
        .map_err(sql_err)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(sql_err)?;
    } else if version < SCHEMA_VERSION {
        return Err(err("VERSION_UNSUPPORTED", "长期问题反馈迁移需要 schema 16"));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    for (name, sql) in [
        ("question_feedback", TABLE),
        ("question_feedback_reset", RESET),
    ] {
        let actual: Option<String> = conn
            .query_row("SELECT sql FROM sqlite_master WHERE name=?", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(sql) {
            return Err(err(
                "BACKUP_INVALID",
                format!("长期问题反馈结构无效：{name}"),
            ));
        }
    }
    let orphaned: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM question_feedback d
         WHERE NOT EXISTS(SELECT 1 FROM question_findings f
                          WHERE f.question_id=d.question_id AND f.digest=d.digest))",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if orphaned {
        return Err(err("BACKUP_INVALID", "长期问题反馈缺少关联线索"));
    }
    Ok(())
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Decision {
    Unreviewed,
    Accepted,
    Rejected,
}

impl Decision {
    fn stored(self) -> Option<&'static str> {
        match self {
            Self::Unreviewed => None,
            Self::Accepted => Some("accepted"),
            Self::Rejected => Some("rejected"),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Review {
    id: String,
    digest: String,
    expected_version: i64,
    expected_feedback: Decision,
    feedback: Decision,
}

impl Store {
    pub(crate) fn question_review(&mut self, value: &Value) -> Result<Value> {
        let review: Review =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let question = questions::get(&tx, &review.id)?;
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM question_findings WHERE question_id=? AND digest=?)",
                params![review.id, review.digest],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if question.version != review.expected_version || !exists {
            return Err(err(
                "QUESTION_FEEDBACK_CONFLICT",
                "问题或线索已变化，请刷新后重试",
            ));
        }
        let previous: Option<String> = tx
            .query_row(
                "SELECT decision FROM question_feedback WHERE question_id=? AND digest=?",
                params![review.id, review.digest],
                |r| r.get(0),
            )
            .optional()
            .map_err(sql_err)?;
        let next = review.feedback.stored();
        if previous.as_deref() != next {
            if previous.as_deref() != review.expected_feedback.stored() {
                return Err(err(
                    "QUESTION_FEEDBACK_CONFLICT",
                    "问题或线索已变化，请刷新后重试",
                ));
            }
            if let Some(decision) = next {
                tx.execute(
                    "INSERT INTO question_feedback VALUES(?,?,?)
                     ON CONFLICT(question_id,digest) DO UPDATE SET decision=excluded.decision",
                    params![review.id, review.digest, decision],
                )
                .map_err(sql_err)?;
            } else {
                tx.execute(
                    "DELETE FROM question_feedback WHERE question_id=? AND digest=?",
                    params![review.id, review.digest],
                )
                .map_err(sql_err)?;
            }
        }
        tx.commit().map_err(sql_err)?;
        Ok(json!({"feedback":next.unwrap_or("unreviewed")}))
    }
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    crate::research_runs::drop_schema(conn);
    conn.execute_batch("DROP TRIGGER question_feedback_reset; DROP TABLE question_feedback;")
        .unwrap();
    conn.execute(
        "DELETE FROM schema_migrations WHERE version=?",
        [SCHEMA_VERSION],
    )
    .unwrap();
}

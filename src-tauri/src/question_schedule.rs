//! Durable local check cadence and summaries for saved questions.
use crate::{
    db::Store,
    model::{err, id, now, sql_err, Result},
    question_findings,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Mutex;

pub(crate) const SCHEMA_VERSION: i64 = 16;
const RETRY_MS: i64 = 60_000;
const CONTINUE_MS: i64 = 5_000;
const DDL: &[(&str, &str)] = &[
    ("question_schedule", "CREATE TABLE question_schedule(
        question_id TEXT PRIMARY KEY NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
        next_at INTEGER NOT NULL DEFAULT 0 CHECK(typeof(next_at)='integer' AND next_at>=0),
        scan_after INTEGER NOT NULL DEFAULT 0 CHECK(typeof(scan_after)='integer' AND scan_after>=0),
        lease TEXT CHECK(lease IS NULL OR length(lease)=36)
    )"),
    ("question_summaries", "CREATE TABLE question_summaries(
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
        checked_at INTEGER NOT NULL CHECK(typeof(checked_at)='integer' AND checked_at>=0),
        new_count INTEGER NOT NULL CHECK(typeof(new_count)='integer' AND new_count>=0),
        invalidated_count INTEGER NOT NULL CHECK(typeof(invalidated_count)='integer' AND invalidated_count>=0),
        CHECK(new_count>0 OR invalidated_count>0)
    )"),
    ("question_summary_page", "CREATE INDEX question_summary_page ON question_summaries(question_id,id)"),
    ("question_schedule_insert", "CREATE TRIGGER question_schedule_insert AFTER INSERT ON questions BEGIN
        INSERT INTO question_schedule(question_id) VALUES(NEW.id);
    END"),
    ("question_schedule_reset", "CREATE TRIGGER question_schedule_reset AFTER UPDATE OF version ON questions
        WHEN OLD.version IS NOT NEW.version BEGIN
            UPDATE question_schedule SET next_at=0,scan_after=0,lease=NULL WHERE question_id=NEW.id;
            DELETE FROM question_summaries WHERE question_id=NEW.id AND (OLD.text IS NOT NEW.text OR OLD.project_id IS NOT NEW.project_id);
        END"),
];

pub(crate) fn is_managed_trigger(name: &str, sql: &str) -> bool {
    DDL.iter().any(|(expected_name, expected_sql)| {
        expected_sql.starts_with("CREATE TRIGGER") && name == *expected_name && sql == *expected_sql
    })
}

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == question_findings::SCHEMA_VERSION {
        crate::db::protect_schema_migration(conn, root, "before-question-schedule-schema-v15")?;
    }
    migrate(conn)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == question_findings::SCHEMA_VERSION {
        crate::db::validate_database(&tx)?;
        for (_, sql) in DDL {
            tx.execute_batch(sql).map_err(sql_err)?;
        }
        tx.execute(
            "INSERT INTO question_schedule(question_id) SELECT id FROM questions",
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
        return Err(err(
            "VERSION_UNSUPPORTED",
            "长期问题定时检查迁移需要 schema 15",
        ));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    for (name, sql) in DDL {
        let actual: Option<String> = conn
            .query_row("SELECT sql FROM sqlite_master WHERE name=?", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(*sql) {
            return Err(err(
                "BACKUP_INVALID",
                format!("长期问题定时检查结构无效：{name}"),
            ));
        }
    }
    let invalid: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM questions q LEFT JOIN question_schedule s ON s.question_id=q.id WHERE s.question_id IS NULL)
             OR EXISTS(SELECT 1 FROM question_schedule s JOIN question_progress p ON p.question_id=s.question_id WHERE s.scan_after>p.generation)",
        [], |r| r.get(0),
    ).map_err(sql_err)?;
    if invalid {
        return Err(err(
            "BACKUP_INVALID",
            "长期问题缺少定时检查状态或扫描位置无效",
        ));
    }
    Ok(())
}

pub(crate) fn invalidate_leases(conn: &Connection) -> Result<()> {
    conn.execute(
        "UPDATE question_schedule SET lease=NULL WHERE lease IS NOT NULL",
        [],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(crate) fn record_summary(
    conn: &Connection,
    question: &str,
    added: usize,
    invalidated: usize,
) -> Result<Option<i64>> {
    if added == 0 && invalidated == 0 {
        return Ok(None);
    }
    let id: i64 = conn.query_row(
        "INSERT INTO question_summaries(question_id,checked_at,new_count,invalidated_count) VALUES(?,?,?,?) RETURNING id",
        params![question,now(),added,invalidated], |r| r.get(0),
    ).map_err(sql_err)?;
    Ok(Some(id))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SummaryPage {
    id: String,
    #[serde(default)]
    before_id: Option<i64>,
}

impl Store {
    pub(crate) fn question_summaries(&self, value: &Value) -> Result<Value> {
        let page: SummaryPage =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if page.before_id.is_some_and(|id| id <= 0) {
            return Err(err("INVALID_INPUT", "摘要页码无效"));
        }
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        crate::questions::get(&tx, &page.id)?;
        let mut statement = tx
            .prepare(
                "SELECT id,checked_at,new_count,invalidated_count FROM question_summaries
             WHERE question_id=?1 AND (?2 IS NULL OR id<?2) ORDER BY id DESC LIMIT 50",
            )
            .map_err(sql_err)?;
        let rows = statement
            .query_map(params![page.id, page.before_id], |r| {
                Ok(json!({
                    "id":r.get::<_,i64>(0)?,"checkedAt":r.get::<_,i64>(1)?,
                    "newCount":r.get::<_,i64>(2)?,"invalidatedCount":r.get::<_,i64>(3)?
                }))
            })
            .map_err(sql_err)?;
        let summaries = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql_err)?;
        Ok(json!({"summaries":summaries}))
    }
}

struct Claim {
    question_id: String,
    version: i64,
    interval_minutes: i64,
    scan_after: i64,
    lease: String,
}

fn claim_due(store: &mut Store, at: i64) -> Result<Option<Claim>> {
    let tx = store
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql_err)?;
    let due: Option<(String, i64, i64, i64)> = tx
        .query_row(
            "SELECT q.id,q.version,q.interval_minutes,s.scan_after FROM question_schedule s
         JOIN questions q ON q.id=s.question_id
         WHERE q.state='active' AND s.next_at<=? ORDER BY s.next_at,q.id LIMIT 1",
            [at],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    let Some((question_id, version, interval_minutes, scan_after)) = due else {
        return Ok(None);
    };
    let lease = id();
    tx.execute(
        "UPDATE question_schedule SET lease=?,next_at=? WHERE question_id=?",
        params![lease, at.saturating_add(RETRY_MS), question_id],
    )
    .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    Ok(Some(Claim {
        question_id,
        version,
        interval_minutes,
        scan_after,
        lease,
    }))
}

/// Process one due batch. Hash original files after releasing the application store lock.
/// The provisional retry time survives process exit and failures before commit.
pub(crate) fn run_due(store: &Mutex<Store>, clock: impl Fn() -> i64) -> Result<Option<i64>> {
    let lock = || {
        store
            .lock()
            .map_err(|_| err("INTERNAL_ERROR", "资料库锁异常，请重启"))
    };
    let (claim, has_more, batch) = {
        let mut store = lock()?;
        let Some(claim) = claim_due(&mut store, clock())? else {
            return Ok(None);
        };
        let request = json!({"id":claim.question_id,"expectedVersion":claim.version});
        let stage = store.questions_stage(&request)?;
        let Some(batch) = store.question_match_plan_after(&request, claim.scan_after)? else {
            return Ok(None);
        };
        (claim, stage["hasMore"] == true, batch)
    };
    let evaluated = batch.evaluate();
    let mut store = lock()?;
    let Some(result) = store.question_match_commit_checked(evaluated, Some(&claim.lease))? else {
        return Ok(None);
    };
    let pending = result["remainingCount"].as_i64().unwrap_or(0) > 0;
    let progressed = result["processedCount"].as_i64().unwrap_or(0) > 0;
    let (delay, scan_after) = if has_more || pending {
        (
            if has_more || progressed {
                CONTINUE_MS
            } else {
                RETRY_MS
            },
            result["scanThrough"].as_i64().unwrap_or(0),
        )
    } else {
        (claim.interval_minutes * 60_000, 0)
    };
    store.conn.execute("UPDATE question_schedule SET next_at=?,scan_after=?,lease=NULL WHERE question_id=? AND lease=?",
        params![clock().saturating_add(delay),scan_after,claim.question_id,claim.lease]).map_err(sql_err)?;
    Ok(result["summaryId"].as_i64())
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    crate::question_feedback::drop_schema(conn);
    for (name, sql) in DDL.iter().rev() {
        let kind = sql.split_ascii_whitespace().nth(1).unwrap();
        conn.execute_batch(&format!("DROP {kind} {name}")).unwrap();
    }
    conn.execute(
        "DELETE FROM schema_migrations WHERE version=?",
        [SCHEMA_VERSION],
    )
    .unwrap();
}

#[cfg(test)]
#[path = "question_schedule_tests.rs"]
mod tests;

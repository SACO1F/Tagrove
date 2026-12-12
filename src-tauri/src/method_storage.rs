//! SQLite storage for immutable method versions and project-local runs.
use super::{MethodDefinition, MethodRun, StepResult, TemplateVersion};
use crate::{
    db::{self, Store},
    model::{err, id, now, sql_err, Result},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Serialize};
use std::path::Path;

pub(crate) const SCHEMA_VERSION: i64 = 22;
const VERSION_BYTES: usize = 147_456;
const RUN_BYTES: usize = 294_912;
const IMMUTABLE: (&str, &str) = (
    "method_template_version_immutable",
    "CREATE TRIGGER method_template_version_immutable BEFORE UPDATE ON method_template_versions BEGIN SELECT RAISE(ABORT,'immutable method template version'); END",
);
const DDL: &[(&str, &str)] = &[
    ("method_template_versions", "CREATE TABLE method_template_versions(
        template_id TEXT NOT NULL,
        version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version BETWEEN 1 AND 9007199254740991),
        snapshot_json TEXT NOT NULL CHECK(typeof(snapshot_json)='text' AND length(CAST(snapshot_json AS BLOB))<=147456 AND json_valid(snapshot_json)),
        PRIMARY KEY(template_id,version)
    )"),
    IMMUTABLE,
    ("method_runs", "CREATE TABLE method_runs(
        id TEXT PRIMARY KEY NOT NULL,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        template_id TEXT NOT NULL,
        template_version INTEGER NOT NULL,
        revision INTEGER NOT NULL CHECK(typeof(revision)='integer' AND revision BETWEEN 1 AND 9007199254740991),
        snapshot_json TEXT NOT NULL CHECK(typeof(snapshot_json)='text' AND length(CAST(snapshot_json AS BLOB))<=294912 AND json_valid(snapshot_json)),
        created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),
        FOREIGN KEY(template_id,template_version) REFERENCES method_template_versions(template_id,version)
    )"),
    ("method_runs_project", "CREATE INDEX method_runs_project ON method_runs(project_id,created_at DESC,id)"),
];

pub(crate) fn is_managed_trigger(name: &str, sql: &str) -> bool {
    (name, sql) == IMMUTABLE
}

pub(crate) fn migrate(conn: &Connection, protection_root: Option<&Path>) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    match version {
        crate::branches::operations::SCHEMA_VERSION => {
            db::validate_database(&tx)?;
            if let Some(root) = protection_root {
                db::protect_schema_migration_locked(&tx, root, "before-methods-schema-v21")?;
            }
            for (_, sql) in DDL {
                tx.execute_batch(sql).map_err(sql_err)?;
            }
            tx.execute(
                "INSERT INTO schema_migrations VALUES(?,?)",
                params![SCHEMA_VERSION, now()],
            )
            .map_err(sql_err)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(sql_err)?;
        }
        SCHEMA_VERSION => {}
        _ => return Err(err("VERSION_UNSUPPORTED", "方法模板迁移需要 schema 21")),
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

fn actual_ddl(conn: &Connection, name: &str) -> Result<Option<String>> {
    conn.query_row("SELECT sql FROM sqlite_master WHERE name=?", [name], |r| {
        r.get(0)
    })
    .optional()
    .map_err(sql_err)
}

pub(crate) fn validate_legacy(conn: &Connection) -> Result<()> {
    for (name, _) in DDL {
        if actual_ddl(conn, name)?.is_some() {
            return Err(invalid("方法结构与声明版本不一致"));
        }
    }
    Ok(())
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    for (name, sql) in DDL {
        if actual_ddl(conn, name)?.as_deref() != Some(*sql) {
            return Err(invalid(format!("方法结构无效 {name}")));
        }
    }
    let registered: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?)",
            [SCHEMA_VERSION],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let gaps: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM method_template_versions GROUP BY template_id HAVING MIN(version)<>1 OR COUNT(*)<>MAX(version))",
        [], |r| r.get(0),
    ).map_err(sql_err)?;
    if !registered || gaps {
        return Err(invalid("方法迁移记录或模板版本序列无效"));
    }
    let mut versions = conn.prepare(
        "SELECT template_id,version,CASE WHEN length(CAST(snapshot_json AS BLOB))<=147456 THEN snapshot_json END FROM method_template_versions",
    ).map_err(sql_err)?;
    let mut rows = versions.query([]).map_err(sql_err)?;
    while let Some(row) = rows.next().map_err(sql_err)? {
        let template_id: String = row.get(0).map_err(sql_err)?;
        decode_version(
            &template_id,
            row.get(1).map_err(sql_err)?,
            row.get(2).map_err(sql_err)?,
        )?;
    }
    let mut runs = conn
        .prepare("SELECT project_id,id FROM method_runs")
        .map_err(sql_err)?;
    let mut rows = runs.query([]).map_err(sql_err)?;
    while let Some(row) = rows.next().map_err(sql_err)? {
        let project_id: String = row.get(0).map_err(sql_err)?;
        let run_id: String = row.get(1).map_err(sql_err)?;
        load_run(conn, &project_id, &run_id).map_err(invalid)?;
    }
    Ok(())
}

fn invalid(message: impl std::fmt::Display) -> String {
    err("BACKUP_INVALID", message)
}

fn encode<T: Serialize>(record: &T) -> Result<String> {
    serde_json::to_string(record).map_err(|e| err("METHOD_INVALID", e))
}

fn decode<T: DeserializeOwned + Serialize>(raw: Option<String>, limit: usize) -> Result<T> {
    let raw = raw
        .filter(|raw| raw.len() <= limit)
        .ok_or_else(|| invalid("方法快照超限"))?;
    let record: T = serde_json::from_str(&raw).map_err(invalid)?;
    if encode(&record).map_err(invalid)? != raw {
        return Err(invalid("方法快照编码无效"));
    }
    Ok(record)
}

fn decode_version(template_id: &str, version: u64, raw: Option<String>) -> Result<TemplateVersion> {
    let template: TemplateVersion = decode(raw, VERSION_BYTES)?;
    template.validate().map_err(invalid)?;
    if template.template_id() != template_id || template.version() != version {
        return Err(invalid("模板快照与存储版本不一致"));
    }
    Ok(template)
}

pub(super) fn load_version(
    conn: &Connection,
    template_id: &str,
    version: Option<u64>,
) -> Result<TemplateVersion> {
    if let Some(version) = version {
        super::version(version)?;
    }
    let (version, raw) = conn.query_row(
        "SELECT version,CASE WHEN length(CAST(snapshot_json AS BLOB))<=147456 THEN snapshot_json END
         FROM method_template_versions WHERE template_id=?1 AND (?2 IS NULL OR version=?2)
         ORDER BY version DESC LIMIT 1",
        params![template_id,version], |r| Ok((r.get(0)?, r.get(1)?)),
    ).optional().map_err(sql_err)?.ok_or_else(|| err("METHOD_NOT_FOUND", "模板版本不存在"))?;
    decode_version(template_id, version, raw)
}

pub(super) fn load_run(conn: &Connection, project_id: &str, run_id: &str) -> Result<MethodRun> {
    let (template_id, template_version, revision, raw): (String, u64, u64, Option<String>) = conn.query_row(
        "SELECT template_id,template_version,revision,CASE WHEN length(CAST(snapshot_json AS BLOB))<=294912 THEN snapshot_json END
         FROM method_runs WHERE project_id=? AND id=?",
        params![project_id,run_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
    ).optional().map_err(sql_err)?.ok_or_else(|| err("METHOD_NOT_FOUND", "当前项目中没有此运行实例"))?;
    let run: MethodRun = decode(raw, RUN_BYTES)?;
    run.validate().map_err(invalid)?;
    if run.id() != run_id
        || run.project_id() != project_id
        || run.revision() != revision
        || run.template()
            != &load_version(conn, &template_id, Some(template_version)).map_err(invalid)?
    {
        return Err(invalid("运行实例的归属、修订或模板快照不一致"));
    }
    Ok(run)
}

pub(super) fn project_scope(conn: &Connection, project_id: &str, write: bool) -> Result<()> {
    let state: String = conn
        .query_row("SELECT state FROM projects WHERE id=?", [project_id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("METHOD_SCOPE", "项目不存在"))?;
    if write && state != "active" {
        return Err(err("METHOD_ARCHIVED", "归档项目的运行实例为只读"));
    }
    Ok(())
}

fn insert_version(conn: &Connection, template: &TemplateVersion) -> Result<()> {
    conn.execute(
        "INSERT INTO method_template_versions(template_id,version,snapshot_json) VALUES(?,?,?)",
        params![
            template.template_id(),
            template.version(),
            encode(template)?
        ],
    )
    .map_err(sql_err)?;
    Ok(())
}

impl Store {
    pub(super) fn create_method(&self, definition: MethodDefinition) -> Result<TemplateVersion> {
        let template = TemplateVersion::first(id(), definition)?;
        insert_version(&self.conn, &template)?;
        Ok(template)
    }

    pub(super) fn revise_method(
        &mut self,
        template_id: &str,
        expected_version: u64,
        definition: MethodDefinition,
    ) -> Result<TemplateVersion> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let next = load_version(&tx, template_id, None)?.revise(expected_version, definition)?;
        insert_version(&tx, &next)?;
        tx.commit().map_err(sql_err)?;
        Ok(next)
    }

    pub(super) fn start_method_run(
        &mut self,
        project_id: &str,
        template_id: &str,
        version: u64,
        selected_steps: &[String],
    ) -> Result<MethodRun> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        project_scope(&tx, project_id, true)?;
        let template = load_version(&tx, template_id, Some(version))?;
        let run = MethodRun::start(id(), project_id.to_owned(), &template, selected_steps)?;
        tx.execute(
            "INSERT INTO method_runs(id,project_id,template_id,template_version,revision,snapshot_json,created_at) VALUES(?,?,?,?,?,?,?)",
            params![run.id(),project_id,template.template_id(),template.version(),run.revision(),encode(&run)?,now()],
        ).map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        Ok(run)
    }

    pub(super) fn record_method_step(
        &mut self,
        project_id: &str,
        run_id: &str,
        revision: u64,
        step_id: &str,
        result: Option<StepResult>,
    ) -> Result<MethodRun> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        project_scope(&tx, project_id, true)?;
        let mut run = load_run(&tx, project_id, run_id)?;
        run.set_step_result(revision, step_id, result)?;
        if run.revision() != revision {
            tx.execute(
                "UPDATE method_runs SET revision=?,snapshot_json=? WHERE project_id=? AND id=?",
                params![run.revision(), encode(&run)?, project_id, run.id()],
            )
            .map_err(sql_err)?;
        }
        tx.commit().map_err(sql_err)?;
        Ok(run)
    }
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    conn.execute_batch("DROP TABLE IF EXISTS method_runs; DROP TABLE IF EXISTS method_template_versions; DELETE FROM schema_migrations WHERE version=22;").unwrap();
}

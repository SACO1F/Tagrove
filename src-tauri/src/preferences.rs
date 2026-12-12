//! Explicit preferences; independent of favorites, adoption and question judgments.
use crate::{
    db::Store,
    model::{err, now, sql_err, Result},
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(crate) const SCHEMA_VERSION: i64 = 19;
const DDL:&[(&str,&str)]=&[
("preference_scopes", "CREATE TABLE preference_scopes(id TEXT PRIMARY KEY NOT NULL,project_id TEXT UNIQUE REFERENCES projects(id) ON DELETE CASCADE,version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version>0),CHECK((project_id IS NULL AND id='library') OR (project_id IS NOT NULL AND id='project:'||project_id)))"),
("preference_feedback", "CREATE TABLE preference_feedback(scope_id TEXT NOT NULL REFERENCES preference_scopes(id) ON DELETE CASCADE,scene TEXT NOT NULL CHECK(length(scene) BETWEEN 1 AND 64 AND scene=trim(scene)),dimension TEXT NOT NULL CHECK(dimension IN ('overall','space','shelter','materials','conditions')),target_json TEXT NOT NULL CHECK(json_valid(target_json) AND length(CAST(target_json AS BLOB))<=65536),decision TEXT CHECK(decision IN ('liked','unsuitable')),note TEXT NOT NULL CHECK(length(CAST(note AS BLOB))<=4096),version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version>0),created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),updated_at INTEGER NOT NULL CHECK(typeof(updated_at)='integer' AND updated_at>=created_at),PRIMARY KEY(scope_id,scene,dimension,target_json),CHECK(decision IS NOT NULL OR note=''))")];

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let v: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if v == 18 {
        crate::db::protect_schema_migration(conn, root, "before-preferences-schema-v18")?;
    }
    migrate(conn)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = rusqlite::Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(sql_err)?;
    let v: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if v == 18 {
        crate::db::validate_database(&tx)?;
        for (_, sql) in DDL {
            tx.execute_batch(sql).map_err(sql_err)?;
        }
        tx.execute("INSERT INTO schema_migrations VALUES(19,?)", [now()])
            .map_err(sql_err)?;
        tx.pragma_update(None, "user_version", 19)
            .map_err(sql_err)?;
    } else if v < 19 {
        return Err(err("VERSION_UNSUPPORTED", "偏好迁移需要 schema 18"));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Target {
    #[serde(rename_all = "camelCase")]
    File {
        file_id: String,
        revision: String,
        identity: String,
    },
    #[serde(rename_all = "camelCase")]
    ImageReference {
        reference_id: String,
        reference_version: i64,
        body: crate::evidence_refs::Body,
    },
}
impl Target {
    fn check(&self) -> Result<()> {
        let valid = match self {
            Self::File {
                file_id,
                revision,
                identity,
            } => {
                !file_id.is_empty()
                    && file_id.len() <= 128
                    && !revision.is_empty()
                    && revision.len() <= 1024
                    && !identity.is_empty()
                    && identity.len() <= 1024
            }
            Self::ImageReference {
                reference_id,
                reference_version,
                body,
            } => {
                body.check()?;
                !reference_id.is_empty()
                    && reference_id.len() <= 128
                    && *reference_version > 0
                    && matches!(body, crate::evidence_refs::Body::Image { .. })
            }
        };
        if !valid {
            return Err(err("INVALID_INPUT", "偏好目标无效"));
        }
        Ok(())
    }
    fn file_id(&self) -> &str {
        match self {
            Self::File { file_id, .. } => file_id,
            Self::ImageReference { body, .. } => body.source().0,
        }
    }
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
            return Err(err("BACKUP_INVALID", format!("偏好结构无效：{name}")));
        }
    }
    let mut stmt = conn
        .prepare("SELECT scene,target_json FROM preference_feedback")
        .map_err(sql_err)?;
    for row in stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(sql_err)?
    {
        let (scene, raw) = row.map_err(sql_err)?;
        let target: Target = serde_json::from_str(&raw).map_err(|e| err("BACKUP_INVALID", e))?;
        target.check().map_err(|e| err("BACKUP_INVALID", e))?;
        if scene.trim() != scene || serde_json::to_string(&target).unwrap() != raw {
            return Err(err("BACKUP_INVALID", "偏好快照不是规范形式"));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Put {
    scope: String,
    project_id: Option<String>,
    scene: String,
    dimension: String,
    target: Target,
    decision: String,
    #[serde(default)]
    note: String,
    expected_version: i64,
    expected_scope_version: i64,
}

impl Store {
    pub(crate) fn preferences_put(&mut self, v: &Value) -> Result<Value> {
        let mut q: Put = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        q.scene = q.scene.trim().to_string();
        q.target.check()?;
        if !(1..=64).contains(&q.scene.chars().count())
            || !["overall", "space", "shelter", "materials", "conditions"]
                .contains(&q.dimension.as_str())
            || !["liked", "unsuitable"].contains(&q.decision.as_str())
            || q.note.len() > 4096
            || q.expected_version < 0
            || q.expected_scope_version < 1
        {
            return Err(err("INVALID_INPUT", "偏好输入超出范围"));
        }
        let sid = match (q.scope.as_str(), q.project_id.as_deref()) {
            ("library", None) => "library".to_string(),
            ("project", Some(p)) if !p.is_empty() && p.len() <= 128 => format!("project:{p}"),
            _ => return Err(err("INVALID_INPUT", "必须明确选择反馈范围")),
        };
        // Inspect the physical source as well as the database snapshot. Recheck DB under the write lock.
        let f = self.file_metadata(q.target.file_id())?;
        let live = crate::fsops::inspect(std::path::Path::new(&f.path))?;
        let raw = serde_json::to_string(&q.target).map_err(|e| err("INVALID_INPUT", e))?;
        if raw.len() > 65536 {
            return Err(err("INVALID_INPUT", "偏好快照过大"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let (revision, identity) = match &q.target {
            Target::File {
                revision, identity, ..
            } => (revision.as_str(), identity.as_str()),
            Target::ImageReference {
                reference_id,
                reference_version,
                body,
            } => {
                let r = crate::evidence_refs::snapshot(&tx, reference_id)?;
                if r["state"] != "active"
                    || r["version"] != *reference_version
                    || r["body"] != serde_json::to_value(body).unwrap()
                    || r["fileId"] != q.target.file_id()
                    || (q.scope == "project" && r["projectId"] != q.project_id.as_deref().unwrap())
                {
                    return Err(err("PREFERENCE_STALE", "区域引用已变化"));
                }
                let (_, rev, identity) = body.source();
                (rev, identity)
            }
        };
        let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id=? AND revision=? AND identity=? AND status='available' AND removed_at IS NULL)",params![q.target.file_id(),revision,identity],|r|r.get(0)).map_err(sql_err)?;
        if !valid || live.revision != revision || live.identity != identity {
            return Err(err("PREFERENCE_STALE", "来源已变化或缺失"));
        }
        if let Some(p) = &q.project_id {
            let member:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM projects p JOIN project_files m ON m.project_id=p.id WHERE p.id=? AND p.state='active' AND m.file_id=?)",params![p,q.target.file_id()],|r|r.get(0)).map_err(sql_err)?;
            if !member {
                return Err(err("PREFERENCE_STALE", "项目已归档或来源不在项目中"));
            }
        }
        tx.execute(
            "INSERT OR IGNORE INTO preference_scopes VALUES(?,?,1)",
            params![sid, q.project_id],
        )
        .map_err(sql_err)?;
        let sv: i64 = tx
            .query_row(
                "SELECT version FROM preference_scopes WHERE id=?",
                [&sid],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        let previous:Option<i64>=tx.query_row("SELECT version FROM preference_feedback WHERE scope_id=? AND scene=? AND dimension=? AND target_json=?",params![sid,q.scene,q.dimension,raw],|r|r.get(0)).optional().map_err(sql_err)?;
        if sv != q.expected_scope_version || previous.unwrap_or(0) != q.expected_version {
            return Err(err("VERSION_CONFLICT", "偏好或范围已变化，请重新读取"));
        }
        let version = q
            .expected_version
            .checked_add(1)
            .ok_or_else(|| err("VERSION_CONFLICT", "偏好版本已达上限"))?;
        let stamp = now();
        tx.execute("INSERT INTO preference_feedback VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(scope_id,scene,dimension,target_json) DO UPDATE SET decision=excluded.decision,note=excluded.note,version=excluded.version,updated_at=max(preference_feedback.updated_at,excluded.updated_at)",params![sid,q.scene,q.dimension,raw,q.decision,q.note,version,stamp,stamp]).map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"version":version,"scopeVersion":sv}))
    }
}

#[path = "preferences_ops.rs"]
mod ops;

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;

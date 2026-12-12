//! Opt-in, application-observed history. Reader positions never become history.
use crate::{db::Store, model::*};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
pub const SCHEMA_VERSION: i64 = 9;
const DDL:&[(&str,&str)]=&[
 ("memory_settings","CREATE TABLE memory_settings(id INTEGER PRIMARY KEY CHECK(id=1),enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),retention_days INTEGER NOT NULL DEFAULT 90 CHECK(retention_days IN (30,90,365)),version INTEGER NOT NULL DEFAULT 1 CHECK(typeof(version)='integer' AND version>0))"),
 ("memory_ranges","CREATE TABLE memory_ranges(id TEXT PRIMARY KEY NOT NULL,started_at INTEGER NOT NULL CHECK(typeof(started_at)='integer' AND started_at>=0),ended_at INTEGER CHECK(ended_at IS NULL OR (typeof(ended_at)='integer' AND ended_at>=started_at)))"),
 ("memory_events","CREATE TABLE memory_events(id TEXT PRIMARY KEY NOT NULL,file_id TEXT REFERENCES files(id) ON DELETE SET NULL,project_id TEXT REFERENCES projects(id) ON DELETE SET NULL,source_revision TEXT NOT NULL,identity TEXT NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('viewed','open_original','project_added','adopted','rejected')),occurred_at INTEGER NOT NULL CHECK(typeof(occurred_at)='integer' AND occurred_at>=0),session_id TEXT NOT NULL CHECK(length(session_id) BETWEEN 1 AND 128),dedupe_key TEXT NOT NULL UNIQUE,payload_json TEXT NOT NULL CHECK(json_valid(payload_json) AND json_type(payload_json)='object' AND length(CAST(payload_json AS BLOB))<=1024))"),
 ("memory_file_time","CREATE INDEX memory_file_time ON memory_events(file_id,kind,occurred_at)"),
 ("memory_kind_time","CREATE INDEX memory_kind_time ON memory_events(kind,occurred_at)"),
 ("memory_project_time","CREATE INDEX memory_project_time ON memory_events(project_id,occurred_at)"),
 ("memory_one_open_range","CREATE UNIQUE INDEX memory_one_open_range ON memory_ranges((1)) WHERE ended_at IS NULL"),
];
pub fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == 8 {
        let folder = root.join("backups");
        std::fs::create_dir_all(&folder).map_err(|e| err("STORAGE_ERROR", e))?;
        let path = folder.join("before-memory-schema-v8.sqlite");
        if !path.exists() {
            let temporary =
                tempfile::NamedTempFile::new_in(&folder).map_err(|e| err("STORAGE_ERROR", e))?;
            let mut target = Connection::open(temporary.path()).map_err(sql_err)?;
            rusqlite::backup::Backup::new(conn, &mut target)
                .map_err(sql_err)?
                .run_to_completion(64, Duration::from_millis(1), None)
                .map_err(sql_err)?;
            crate::db::validate_database(&target)?;
            target.close().map_err(|(_, e)| sql_err(e))?;
            temporary
                .as_file()
                .sync_all()
                .map_err(|e| err("STORAGE_ERROR", e))?;
            temporary
                .persist_noclobber(path)
                .map_err(|e| err("STORAGE_ERROR", e))?;
        }
    }
    migrate(conn)
}
pub fn pause(conn: &Connection, time: i64) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version < 9 {
        return Ok(());
    }
    conn.execute(
        "UPDATE memory_settings SET enabled=0,version=version+1 WHERE enabled=1",
        [],
    )
    .map_err(sql_err)?;
    conn.execute(
        "UPDATE memory_ranges SET ended_at=max(started_at,?) WHERE ended_at IS NULL",
        [time],
    )
    .map_err(sql_err)?;
    Ok(())
}
pub fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version >= SCHEMA_VERSION {
        return validate(conn);
    }
    if version != 8 {
        return Err(err("VERSION_UNSUPPORTED", "查看记录迁移需要 schema 8"));
    }
    crate::db::validate_database(conn)?;
    let tx = conn.unchecked_transaction().map_err(sql_err)?;
    for (_, sql) in DDL {
        tx.execute_batch(sql).map_err(sql_err)?;
    }
    tx.execute("INSERT INTO memory_settings(id) VALUES(1)", [])
        .map_err(sql_err)?;
    tx.execute("INSERT INTO schema_migrations VALUES(9,?)", [now()])
        .map_err(sql_err)?;
    tx.pragma_update(None, "user_version", 9).map_err(sql_err)?;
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
            return Err(err("BACKUP_INVALID", format!("查看记录结构无效：{name}")));
        }
    }
    let settings: i64 = conn
        .query_row("SELECT COUNT(*) FROM memory_settings WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(sql_err)?;
    if settings != 1 {
        return Err(err("BACKUP_INVALID", "缺少查看记录设置"));
    }
    let (enabled,open):(i64,i64)=conn.query_row("SELECT enabled,(SELECT COUNT(*) FROM memory_ranges WHERE ended_at IS NULL) FROM memory_settings WHERE id=1",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(sql_err)?;
    if enabled != open {
        return Err(err("BACKUP_INVALID", "记录开关与历史范围不一致"));
    }
    Ok(())
}
pub fn prune(conn: &Connection, time: i64) -> Result<()> {
    let days: i64 = conn
        .query_row(
            "SELECT retention_days FROM memory_settings WHERE id=1",
            [],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let floor = (time - days * 86_400_000).max(0);
    conn.execute("DELETE FROM memory_events WHERE occurred_at<?", [floor])
        .map_err(sql_err)?;
    conn.execute(
        "DELETE FROM memory_ranges WHERE ended_at IS NOT NULL AND ended_at<?",
        [floor],
    )
    .map_err(sql_err)?;
    conn.execute("UPDATE memory_ranges SET started_at=? WHERE started_at<? AND (ended_at IS NULL OR ended_at>=?)",params![floor,floor,floor]).map_err(sql_err)?;
    Ok(())
}
pub fn status(conn: &Connection) -> Result<Value> {
    let time = now();
    let (enabled, days, version): (bool, i64, i64) = conn
        .query_row(
            "SELECT enabled,retention_days,version FROM memory_settings WHERE id=1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(sql_err)?;
    let floor = (time - days * 86_400_000).max(0);
    let mut stmt=conn.prepare("SELECT max(started_at,?),ended_at FROM memory_ranges WHERE ended_at IS NULL OR ended_at>=? ORDER BY started_at").map_err(sql_err)?;
    let ranges = stmt
        .query_map(params![floor, floor], |r| {
            Ok(json!({"from":r.get::<_,i64>(0)?,"toExclusive":r.get::<_,Option<i64>>(1)?}))
        })
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let counts:Value=conn.query_row("SELECT COUNT(*),COALESCE(SUM(kind='viewed'),0) FROM memory_events WHERE occurred_at>=?",[floor],|r|Ok(json!({"events":r.get::<_,i64>(0)?,"viewed":r.get::<_,i64>(1)?}))).map_err(sql_err)?;
    Ok(
        json!({"enabled":enabled,"retentionDays":days,"version":version,"retainedFrom":floor,"ranges":ranges,"counts":counts,"completeHistory":false}),
    )
}
fn append(
    conn: &Connection,
    fid: &str,
    pid: Option<&str>,
    kind: &str,
    session: &str,
    key: &str,
    time: i64,
) -> Result<()> {
    let enabled: bool = conn
        .query_row("SELECT enabled FROM memory_settings WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(sql_err)?;
    if !enabled {
        return Ok(());
    }
    prune(conn, time)?;
    conn.execute("INSERT INTO memory_events(id,file_id,project_id,source_revision,identity,kind,occurred_at,session_id,dedupe_key,payload_json) SELECT ?,id,?,revision,identity,?,?,?,?,? FROM files WHERE id=?",params![id(),pid,kind,time,session,key,"{\"format\":1}",fid]).map_err(sql_err)?;
    Ok(())
}
pub fn project_change(
    conn: &Connection,
    pid: &str,
    kind: &str,
    before: &Value,
    after: &Value,
    time: i64,
) -> Result<()> {
    if kind != "project.member.put" {
        return Ok(());
    }
    let Some(fid) = after["fileId"].as_str() else {
        return Ok(());
    };
    if before.is_null() {
        append(
            conn,
            fid,
            Some(pid),
            "project_added",
            "operation",
            &id(),
            time,
        )?;
    }
    if after["state"] != before["state"] {
        if let Some(state) = after["state"]
            .as_str()
            .filter(|s| ["adopted", "rejected"].contains(s))
        {
            append(conn, fid, Some(pid), state, "operation", &id(), time)?;
        }
    }
    Ok(())
}
#[derive(Default)]
pub struct Tracker {
    sessions: HashMap<String, Episode>,
    session_id: String,
}
struct Episode {
    fid: String,
    revision: String,
    identity: String,
    started: Instant,
    last: Instant,
    done: bool,
    config_version: i64,
}
impl Tracker {
    pub fn clear(&mut self) {
        self.sessions.clear();
        if self.session_id.is_empty() {
            self.session_id = id();
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Begin {
    id: String,
    revision: String,
    identity: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Token {
    token: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Settings {
    expected_version: i64,
    enabled: bool,
    retention_days: i64,
}
impl Store {
    pub fn memory_status(&mut self) -> Result<Value> {
        let tx = self.conn.transaction().map_err(sql_err)?;
        prune(&tx, now())?;
        tx.commit().map_err(sql_err)?;
        status(&self.conn)
    }

    pub fn memory_settings(&mut self, v: &Value) -> Result<Value> {
        let q: Settings = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if ![30, 90, 365].contains(&q.retention_days) {
            return Err(err("INVALID_INPUT", "记录保留范围需为 30、90 或 365 天"));
        }
        let tx = self.conn.transaction().map_err(sql_err)?;
        let (enabled, version): (bool, i64) = tx
            .query_row(
                "SELECT enabled,version FROM memory_settings WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(sql_err)?;
        if version != q.expected_version {
            return Err(err("VERSION_CONFLICT", "记录设置已变化，请刷新后重试"));
        }
        let time = now();
        if enabled != q.enabled {
            if q.enabled {
                tx.execute(
                    "INSERT INTO memory_ranges VALUES(?,?,NULL)",
                    params![id(), time],
                )
                .map_err(sql_err)?;
            } else {
                tx.execute(
                    "UPDATE memory_ranges SET ended_at=max(started_at,?) WHERE ended_at IS NULL",
                    [time],
                )
                .map_err(sql_err)?;
            }
        }
        tx.execute(
            "UPDATE memory_settings SET enabled=?,retention_days=?,version=version+1 WHERE id=1",
            params![q.enabled, q.retention_days],
        )
        .map_err(sql_err)?;
        prune(&tx, time)?;
        tx.commit().map_err(sql_err)?;
        self.viewing.clear();
        status(&self.conn)
    }
    pub fn memory_clear(&mut self, v: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Clear {
            expected_version: i64,
        }
        let q: Clear = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self.conn.transaction().map_err(sql_err)?;
        let (enabled, version): (bool, i64) = tx
            .query_row(
                "SELECT enabled,version FROM memory_settings WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(sql_err)?;
        if version != q.expected_version {
            return Err(err("VERSION_CONFLICT", "记录设置已变化，请刷新后重试"));
        }
        tx.execute("DELETE FROM memory_events", [])
            .map_err(sql_err)?;
        tx.execute("DELETE FROM memory_ranges", [])
            .map_err(sql_err)?;
        if enabled {
            tx.execute(
                "INSERT INTO memory_ranges VALUES(?,?,NULL)",
                params![id(), now()],
            )
            .map_err(sql_err)?;
        }
        tx.execute(
            "UPDATE memory_settings SET version=version+1 WHERE id=1",
            [],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        self.viewing.clear();
        status(&self.conn)
    }
    pub fn memory_view(&mut self, action: &str, v: &Value, foreground: bool) -> Result<Value> {
        if action == "memory.view.begin" {
            let q: Begin =
                serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
            let (enabled, config_version): (bool, i64) = self
                .conn
                .query_row(
                    "SELECT enabled,version FROM memory_settings WHERE id=1",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(sql_err)?;
            if !enabled || !foreground {
                return Ok(json!({"token":null}));
            }
            let f = self.file_metadata(&q.id)?;
            if f.status != "available" || f.revision != q.revision || f.identity != q.identity {
                return Err(err("FILE_CHANGED", "资料已变化，查看记录未写入"));
            }
            let instant = Instant::now();
            self.viewing
                .sessions
                .retain(|_, s| instant.duration_since(s.last) < Duration::from_secs(3));
            if self.viewing.sessions.len() >= 16 {
                return Err(err("INVALID_INPUT", "展示会话数量超出范围"));
            }
            if self.viewing.session_id.is_empty() {
                self.viewing.session_id = id();
            }
            let token = id();
            self.viewing.sessions.insert(
                token.clone(),
                Episode {
                    fid: q.id,
                    revision: q.revision,
                    identity: q.identity,
                    started: instant,
                    last: instant,
                    done: false,
                    config_version,
                },
            );
            return Ok(json!({"token":token}));
        }
        let q: Token = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if action == "memory.view.end" || !foreground {
            self.viewing.sessions.remove(&q.token);
            return Ok(json!({"recorded":false}));
        }
        let instant = Instant::now();
        let Some(episode) = self.viewing.sessions.get_mut(&q.token) else {
            return Ok(json!({"expired":true,"recorded":false}));
        };
        let (enabled, version): (bool, i64) = self
            .conn
            .query_row(
                "SELECT enabled,version FROM memory_settings WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(sql_err)?;
        if !enabled || version != episode.config_version {
            self.viewing.sessions.remove(&q.token);
            return Ok(json!({"expired":true,"recorded":false}));
        }
        if instant.duration_since(episode.last) > Duration::from_millis(1500) {
            self.viewing.sessions.remove(&q.token);
            return Ok(json!({"expired":true,"recorded":false}));
        }
        episode.last = instant;
        if episode.done {
            return Ok(json!({"recorded":false,"complete":true}));
        }
        if instant.duration_since(episode.started) < Duration::from_secs(2) {
            return Ok(json!({"recorded":false}));
        }
        let fid = episode.fid.clone();
        let revision = episode.revision.clone();
        let identity = episode.identity.clone();
        let f = self.file_metadata(&fid)?;
        if f.revision != revision || f.identity != identity || f.status != "available" {
            self.viewing.sessions.remove(&q.token);
            return Err(err("FILE_CHANGED", "资料已变化，查看记录未写入"));
        }
        let tx = self.conn.transaction().map_err(sql_err)?;
        let time = now();
        prune(&tx, time)?;
        let recent:i64=tx.query_row("SELECT COUNT(*) FROM memory_events WHERE kind='viewed' AND session_id=? AND file_id=? AND occurred_at>?",params![self.viewing.session_id,fid,time-30_000],|r|r.get(0)).map_err(sql_err)?;
        if recent == 0 {
            append(
                &tx,
                &fid,
                None,
                "viewed",
                &self.viewing.session_id,
                &q.token,
                time,
            )?;
        }
        tx.commit().map_err(sql_err)?;
        if let Some(s) = self.viewing.sessions.get_mut(&q.token) {
            s.done = true;
        }
        Ok(json!({"recorded":recent==0,"complete":true}))
    }
    pub fn memory_open_original(&self, fid: &str) -> Result<()> {
        append(
            &self.conn,
            fid,
            None,
            "open_original",
            "operation",
            &id(),
            now(),
        )
    }
}
#[cfg(test)]
#[path = "memory_events_tests.rs"]
mod tests;

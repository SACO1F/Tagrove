//! Durable definitions for local research questions. Execution is a separate concern.
use crate::{
    db::Store,
    model::{err, id, now, sql_err, Query, Result},
    query_plan::QueryPlan,
};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};

pub(crate) const SCHEMA_VERSION: i64 = 13;
const MAX_QUESTIONS: i64 = 1000;
const MAX_VERSION: i64 = 9_007_199_254_740_991;
const DDL: &str = "CREATE TABLE questions(
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id) BETWEEN 1 AND 128),
    project_id TEXT REFERENCES projects(id) ON DELETE RESTRICT,
    text TEXT NOT NULL CHECK(length(text) BETWEEN 1 AND 256 AND length(CAST(text AS BLOB))<=1024),
    plan_json TEXT NOT NULL CHECK(json_valid(plan_json) AND length(CAST(plan_json AS BLOB))<=8192),
    state TEXT NOT NULL CHECK(state IN ('active','paused')),
    interval_minutes INTEGER NOT NULL CHECK(typeof(interval_minutes)='integer' AND interval_minutes BETWEEN 15 AND 10080),
    version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version BETWEEN 1 AND 9007199254740991),
    created_at INTEGER NOT NULL CHECK(typeof(created_at)='integer' AND created_at>=0),
    updated_at INTEGER NOT NULL CHECK(typeof(updated_at)='integer' AND updated_at>=created_at)
)";
const COLUMNS: &str =
    "id,project_id,text,plan_json,state,interval_minutes,version,created_at,updated_at";

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    if conn
        .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
        .map_err(sql_err)?
        == crate::boards_history::SCHEMA_VERSION
    {
        crate::db::protect_schema_migration(conn, root, "before-questions-schema-v12")?;
    }
    migrate(conn)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == crate::boards_history::SCHEMA_VERSION {
        crate::db::validate_database(&tx)?;
        tx.execute_batch(DDL).map_err(sql_err)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(?,?)",
            params![SCHEMA_VERSION, now()],
        )
        .map_err(sql_err)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(sql_err)?;
    } else if version < SCHEMA_VERSION {
        return Err(err("VERSION_UNSUPPORTED", "长期问题迁移需要 schema 12"));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    let schema: Option<String> = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='table' AND name='questions'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if schema.as_deref() != Some(DDL) || count(conn)? > MAX_QUESTIONS {
        return Err(err("BACKUP_INVALID", "长期问题结构或数量无效"));
    }
    let mut statement = conn
        .prepare(&format!("SELECT {COLUMNS} FROM questions"))
        .map_err(sql_err)?;
    let mut rows = statement.query([]).map_err(sql_err)?;
    while let Some(row) = rows.next().map_err(sql_err)? {
        decode(row)?;
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Scope {
    Library {},
    Project {
        #[serde(rename = "projectId")]
        project_id: String,
    },
}

impl Scope {
    fn project_id(&self) -> Option<&str> {
        match self {
            Self::Library {} => None,
            Self::Project { project_id } => Some(project_id),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum State {
    #[default]
    Paused,
    Active,
}

impl State {
    fn key(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Active => "active",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Definition {
    text: String,
    scope: Scope,
    #[serde(default)]
    state: State,
    #[serde(default = "default_interval")]
    interval_minutes: u32,
}

fn default_interval() -> u32 {
    1440
}

impl Definition {
    fn check(&self) -> Result<()> {
        if self.text.is_empty()
            || self.text != self.text.trim()
            || self.text.chars().count() > 256
            || self.text.contains('\0')
            || !(15..=10080).contains(&self.interval_minutes)
            || self
                .scope
                .project_id()
                .is_some_and(|id| id.is_empty() || id.len() > 128)
        {
            return Err(err(
                "INVALID_INPUT",
                "问题需为 1—256 字符，检查间隔需为 15—10080 分钟",
            ));
        }
        Ok(())
    }

    fn plan(&self) -> QueryPlan {
        let mut plan = QueryPlan::from_legacy(&Query {
            text: self.text.clone(),
            scope: "all".into(),
            search_mode: "unified".into(),
            search_scope: "all".into(),
            sort: "relevance".into(),
            direction: "desc".into(),
            limit: 100,
            ..Default::default()
        });
        plan.constraints.project_id = self.scope.project_id().map(str::to_owned);
        plan
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Question {
    id: String,
    definition: Definition,
    pub(crate) plan: QueryPlan,
    pub(crate) version: i64,
    created_at: i64,
    updated_at: i64,
}

impl Question {
    pub(crate) fn active(&self) -> bool {
        self.definition.state == State::Active
    }
}

fn invalid_saved() -> String {
    err("BACKUP_INVALID", "长期问题定义或查询计划无效")
}

fn decode(row: &Row<'_>) -> Result<Question> {
    let project_id: Option<String> = row.get(1).map_err(sql_err)?;
    let state: String = row.get(4).map_err(sql_err)?;
    let definition = Definition {
        text: row.get(2).map_err(sql_err)?,
        scope: project_id.map_or(Scope::Library {}, |project_id| Scope::Project {
            project_id,
        }),
        state: match state.as_str() {
            "active" => State::Active,
            "paused" => State::Paused,
            _ => return Err(invalid_saved()),
        },
        interval_minutes: row.get(5).map_err(sql_err)?,
    };
    definition.check().map_err(|_| invalid_saved())?;
    let raw: String = row.get(3).map_err(sql_err)?;
    let plan: QueryPlan = serde_json::from_str(&raw).map_err(|_| invalid_saved())?;
    if plan != definition.plan() {
        return Err(invalid_saved());
    }
    Ok(Question {
        id: row.get(0).map_err(sql_err)?,
        definition,
        plan,
        version: row.get(6).map_err(sql_err)?,
        created_at: row.get(7).map_err(sql_err)?,
        updated_at: row.get(8).map_err(sql_err)?,
    })
}

fn count(conn: &Connection) -> Result<i64> {
    conn.query_row("SELECT COUNT(*) FROM questions", [], |row| row.get(0))
        .map_err(sql_err)
}

pub(crate) fn get(conn: &Connection, id: &str) -> Result<Question> {
    let mut statement = conn
        .prepare(&format!("SELECT {COLUMNS} FROM questions WHERE id=?"))
        .map_err(sql_err)?;
    let mut rows = statement.query([id]).map_err(sql_err)?;
    decode(
        rows.next()
            .map_err(sql_err)?
            .ok_or_else(|| err("QUESTION_NOT_FOUND", "长期问题已不存在"))?,
    )
}

fn parse<T: DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    #[serde(default)]
    offset: u32,
    #[serde(default = "page_size")]
    limit: u32,
}

fn page_size() -> u32 {
    50
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Update {
    id: String,
    expected_version: i64,
    definition: Definition,
}

impl Store {
    pub(crate) fn questions_read(&self, action: &str, value: &Value) -> Result<Value> {
        match action {
            "questions.get" => Ok(json!({"question": get(&self.conn, &parse::<Get>(value)?.id)?})),
            "questions.list" => {
                let page: Page = parse(value)?;
                if !(1..=100).contains(&page.limit) {
                    return Err(err("INVALID_INPUT", "分页范围无效"));
                }
                let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
                let total = count(&tx)?;
                let mut statement = tx
                    .prepare(&format!(
                    "SELECT {COLUMNS} FROM questions ORDER BY created_at DESC,id LIMIT ? OFFSET ?"
                ))
                    .map_err(sql_err)?;
                let mut rows = statement
                    .query(params![page.limit, page.offset])
                    .map_err(sql_err)?;
                let mut questions = Vec::new();
                while let Some(row) = rows.next().map_err(sql_err)? {
                    questions.push(decode(row)?);
                }
                Ok(json!({"questions": questions, "total": total}))
            }
            _ => Err(err("INVALID_INPUT", "未知长期问题读取操作")),
        }
    }

    pub(crate) fn questions_mutate(&mut self, action: &str, value: &Value) -> Result<Value> {
        let (mut definition, update) = match action {
            "questions.create" => (parse(value)?, None),
            "questions.update" => {
                let q: Update = parse(value)?;
                (q.definition, Some((q.id, q.expected_version)))
            }
            _ => return Err(err("INVALID_INPUT", "未知长期问题写入操作")),
        };
        definition.text = definition.text.trim().to_owned();
        definition.check()?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        if let Some(project_id) = definition.scope.project_id() {
            crate::projects::project(&tx, project_id)?;
        }
        let plan = definition.plan();
        let serialized = serde_json::to_string(&plan).map_err(|e| err("INVALID_INPUT", e))?;
        let (id, version, created_at, updated_at) = if let Some((id, expected)) = update {
            let old = get(&tx, &id)?;
            if old.version != expected {
                return Err(err("VERSION_CONFLICT", "长期问题已变化，请刷新后重试"));
            }
            if old.definition == definition {
                return Ok(json!({"question": old}));
            }
            if old.version >= MAX_VERSION {
                return Err(err("QUESTION_LIMIT", "长期问题版本已达上限"));
            }
            let version = old.version + 1;
            let updated = now().max(old.updated_at);
            tx.execute("UPDATE questions SET project_id=?,text=?,plan_json=?,state=?,interval_minutes=?,version=?,updated_at=? WHERE id=?",
                params![definition.scope.project_id(),definition.text,serialized,definition.state.key(),definition.interval_minutes,version,updated,id]).map_err(sql_err)?;
            (id, version, old.created_at, updated)
        } else {
            if count(&tx)? >= MAX_QUESTIONS {
                return Err(err("QUESTION_LIMIT", "长期问题已达 1000 条上限"));
            }
            let id = id();
            let time = now();
            tx.execute(
                "INSERT INTO questions VALUES(?,?,?,?,?,?,1,?,?)",
                params![
                    id,
                    definition.scope.project_id(),
                    definition.text,
                    serialized,
                    definition.state.key(),
                    definition.interval_minutes,
                    time,
                    time
                ],
            )
            .map_err(sql_err)?;
            (id, 1, time, time)
        };
        tx.commit().map_err(sql_err)?;
        Ok(json!({"question": Question { id, definition, plan, version, created_at, updated_at }}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fsops::TmpDir;

    #[test]
    fn durable_plan_scope_and_state_are_versioned_across_connections() {
        let dir = TmpDir::new();
        let root = dir.path().join("library");
        let mut first = Store::open(&root).unwrap();
        let project = first
            .projects_mutate("projects.create", &json!({"name":"公共空间"}))
            .unwrap();
        let created = first
            .questions_mutate(
                "questions.create",
                &json!({
                    "text":"  雨棚与入口 😀  ",
                    "scope":{"kind":"project","projectId":project["project"]["id"]}
                }),
            )
            .unwrap()["question"]
            .clone();
        assert_eq!(created["definition"]["text"], "雨棚与入口 😀");
        assert_eq!(created["definition"]["state"], "paused");
        assert_eq!(created["definition"]["intervalMinutes"], 1440);
        assert_eq!(
            created["plan"]["constraints"]["projectId"],
            project["project"]["id"]
        );
        assert_eq!(created["plan"]["retrieval"], "local");
        assert_eq!(created["plan"]["options"]["semanticSession"], "");
        let mut second = Store::open(&root).unwrap();
        let id = &created["id"];
        assert_eq!(
            second
                .questions_read("questions.get", &json!({"id":id}))
                .unwrap()["question"],
            created
        );
        let mut definition = created["definition"].clone();
        definition["state"] = json!("active");
        definition["intervalMinutes"] = json!(60);
        let request = json!({"id":id,"expectedVersion":1,"definition":definition});
        let resumed = first
            .questions_mutate("questions.update", &request)
            .unwrap()["question"]
            .clone();
        assert_eq!(resumed["version"], 2);
        assert_eq!(resumed["plan"], created["plan"]);
        assert!(second
            .questions_mutate("questions.update", &request)
            .unwrap_err()
            .starts_with("VERSION_CONFLICT:"));
        let noop = json!({"id":id,"expectedVersion":2,"definition":definition});
        assert_eq!(
            first.questions_mutate("questions.update", &noop).unwrap()["question"],
            resumed
        );

        definition["state"] = json!("paused");
        definition["scope"] = json!({"kind":"library"});
        let updated = second
            .questions_mutate(
                "questions.update",
                &json!({"id":id,"expectedVersion":2,"definition":definition}),
            )
            .unwrap();
        assert_eq!(updated["question"]["version"], 3);
        assert!(updated["question"]["plan"]["constraints"]["projectId"].is_null());
        let list = first
            .questions_read("questions.list", &json!({"limit":1}))
            .unwrap();
        assert_eq!(list, json!({"questions":[updated["question"]],"total":1}));
        assert_eq!(
            first
                .questions_read("questions.list", &json!({"offset":1}))
                .unwrap(),
            json!({"questions":[],"total":1})
        );
    }

    #[test]
    fn malformed_requests_and_saved_plan_tampering_are_rejected() {
        let dir = TmpDir::new();
        let mut store = Store::open(&dir.path().join("library")).unwrap();
        for invalid in [
            json!({"text":" ","scope":{"kind":"library"}}),
            json!({"text":"问题","scope":{"kind":"library"},"intervalMinutes":14}),
            json!({"text":"问题","scope":{"kind":"library"},"semanticSession":"temporary"}),
            json!({"text":"问题","scope":{"kind":"project","projectId":"missing"}}),
            json!({"text":"问题","scope":{"kind":"library","projectId":"hidden"}}),
        ] {
            assert!(
                store
                    .questions_mutate("questions.create", &invalid)
                    .is_err(),
                "{invalid}"
            );
        }
        assert_eq!(count(&store.conn).unwrap(), 0);
        let question = store
            .questions_mutate(
                "questions.create",
                &json!({"text":"问题","scope":{"kind":"library"}}),
            )
            .unwrap();
        let id = question["question"]["id"].as_str().unwrap();
        store.conn.execute("UPDATE questions SET plan_json=json_set(plan_json, '$.options.semanticSession', 'temporary') WHERE id=?", [id]).unwrap();
        assert!(store.validate().unwrap_err().starts_with("BACKUP_INVALID:"));
        assert!(store
            .questions_read("questions.get", &json!({"id":id}))
            .is_err());
    }

    #[test]
    fn migration_protects_v12_and_restore_round_trips_questions() {
        let dir = TmpDir::new();
        let root = dir.path().join("library");
        let mut store = Store::open(&root).unwrap();
        let project = store
            .projects_mutate("projects.create", &json!({"name":"旧项目"}))
            .unwrap();
        let old_backups: std::collections::BTreeSet<_> = std::fs::read_dir(root.join("backups"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        crate::question_matches::drop_schema(&store.conn);
        store.conn.execute_batch(
            "DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;PRAGMA user_version=12;
             CREATE TEMP TRIGGER fail_migration BEFORE INSERT ON schema_migrations
             WHEN NEW.version=13 BEGIN SELECT RAISE(ABORT,'migration test');END;"
        ).unwrap();
        assert!(migrate(&store.conn).is_err());
        store.validate().unwrap();
        assert_eq!(
            store
                .conn
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            12
        );
        let legacy = dir.path().join("v12.sqtagbackup");
        store.export_backup(&legacy).unwrap();
        drop(store);

        let mut store = Store::open(&root).unwrap();
        let protected = std::fs::read_dir(root.join("backups"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|entry| {
                !old_backups.contains(entry)
                    && entry
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("before-questions-schema-v12-")
            })
            .unwrap();
        let old = Connection::open(protected).unwrap();
        crate::db::validate_database(&old).unwrap();
        let project_id = project["project"]["id"].as_str().unwrap();
        assert_eq!(
            crate::projects::project(&old, project_id).unwrap(),
            project["project"]
        );
        let saved = store.questions_mutate("questions.create", &json!({
            "text":"空间边界","scope":{"kind":"project","projectId":project_id},"state":"active"
        })).unwrap();
        let current = dir.path().join("v13.sqtagbackup");
        store.export_backup(&current).unwrap();
        store.restore_backup(&legacy).unwrap();
        assert_eq!(count(&store.conn).unwrap(), 0);
        assert_eq!(
            crate::projects::project(&store.conn, project_id).unwrap(),
            project["project"]
        );
        store.restore_backup(&current).unwrap();
        assert_eq!(
            store
                .questions_read("questions.get", &json!({"id":saved["question"]["id"]}))
                .unwrap(),
            saved
        );
        store.validate().unwrap();
    }
}

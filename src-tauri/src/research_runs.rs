//! Saved research snapshots and separate human confirmations.
use crate::{
    db::Store,
    model::{err, now, sql_err, Result},
    projects, question_feedback,
    research::{self, Answer, Excerpt, Search},
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(crate) const SCHEMA_VERSION: i64 = 18;
const MAX_RUNS: i64 = 1000;
const TABLE: &str = "CREATE TABLE research_runs(
    id TEXT PRIMARY KEY NOT NULL CHECK(length(id) BETWEEN 1 AND 128),
    project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    generated_at INTEGER NOT NULL CHECK(typeof(generated_at)='integer' AND generated_at>=0),
    draft_json TEXT NOT NULL CHECK(json_valid(draft_json) AND length(CAST(draft_json AS BLOB))<=131072),
    conclusion TEXT,
    confirmed_at INTEGER,
    CHECK((conclusion IS NULL AND confirmed_at IS NULL) OR
          (conclusion IS NOT NULL AND length(CAST(conclusion AS BLOB)) BETWEEN 1 AND 16384
           AND typeof(confirmed_at)='integer' AND confirmed_at>=generated_at))
)";
const INDEX: &str =
    "CREATE INDEX research_runs_project ON research_runs(project_id,generated_at DESC,id)";

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Draft {
    pub(crate) search: Search,
    pub(crate) model: String,
    pub(crate) generated_at: i64,
    pub(crate) evidence: Vec<Excerpt>,
    pub(crate) answer: Answer,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) case_labels: Vec<String>,
}

impl Draft {
    pub(crate) fn preview(&self) -> Result<Value> {
        let mut result = self
            .answer
            .render(&self.evidence, self.search.task.as_ref())?;
        if !self.case_labels.is_empty() {
            result["caseLabels"] = json!(self.case_labels);
        }
        result["projectId"] = json!(self.search.project_id);
        result["search"] = json!(self.search);
        result["model"] = json!(self.model);
        result["generatedAt"] = json!(self.generated_at);
        result["evidence"] = json!(self
            .evidence
            .iter()
            .map(Excerpt::preview)
            .collect::<Vec<_>>());
        Ok(result)
    }

    fn validate(&self, project_id: &str, generated_at: i64) -> Result<()> {
        if self.search.project_id != project_id
            || self.generated_at != generated_at
            || self.model.trim().is_empty()
            || self.model.len() > 200
            || !(1..=256).contains(&self.search.question.trim().chars().count())
            || !(1..=16).contains(&self.evidence.len())
        {
            return Err(invalid());
        }
        for (index, excerpt) in self.evidence.iter().enumerate() {
            excerpt.check_snapshot(index + 1).map_err(|_| invalid())?;
        }
        if self.case_labels.len()
            != self
                .search
                .task
                .as_ref()
                .map_or(0, |task| task.cases().len())
        {
            return Err(invalid());
        }
        self.answer
            .render(&self.evidence, self.search.task.as_ref())
            .map_err(|_| invalid())?;
        Ok(())
    }
}

fn invalid() -> String {
    err("BACKUP_INVALID", "研究运行记录无效")
}

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    if schema(conn)? == question_feedback::SCHEMA_VERSION {
        crate::db::protect_schema_migration(conn, root, "before-research-runs-schema-v17")?;
    }
    migrate(conn)
}

fn schema(conn: &Connection) -> Result<i64> {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    if schema(&tx)? == question_feedback::SCHEMA_VERSION {
        crate::db::validate_database(&tx)?;
        tx.execute_batch(TABLE).map_err(sql_err)?;
        tx.execute_batch(INDEX).map_err(sql_err)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(?,?)",
            params![SCHEMA_VERSION, now()],
        )
        .map_err(sql_err)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(sql_err)?;
    } else if schema(&tx)? < SCHEMA_VERSION {
        return Err(err("VERSION_UNSUPPORTED", "研究记录迁移需要 schema 17"));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    for (name, expected) in [("research_runs", TABLE), ("research_runs_project", INDEX)] {
        let actual: Option<String> = conn
            .query_row("SELECT sql FROM sqlite_master WHERE name=?", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(expected) {
            return Err(invalid());
        }
    }
    let mut query = conn
        .prepare("SELECT project_id,generated_at,draft_json,conclusion FROM research_runs LIMIT ?")
        .map_err(sql_err)?;
    let mut rows = query.query([MAX_RUNS + 1]).map_err(sql_err)?;
    let mut count = 0;
    while let Some(row) = rows.next().map_err(sql_err)? {
        count += 1;
        if count > MAX_RUNS {
            return Err(invalid());
        }
        let project: String = row.get(0).map_err(sql_err)?;
        let time = row.get(1).map_err(sql_err)?;
        let payload: String = row.get(2).map_err(sql_err)?;
        let conclusion: Option<String> = row.get(3).map_err(sql_err)?;
        let draft: Draft = serde_json::from_str(&payload).map_err(|_| invalid())?;
        draft.validate(&project, time)?;
        if conclusion
            .as_deref()
            .is_some_and(|text| !valid_conclusion(text))
        {
            return Err(invalid());
        }
    }
    Ok(())
}

fn valid_conclusion(text: &str) -> bool {
    !text.trim().is_empty() && text.len() <= 16384 && !text.contains('\0')
}

fn source_status(store: &Store, draft: &Draft) -> Result<&'static str> {
    match research::check_sources(store, &draft.search.project_id, &draft.evidence) {
        Ok(()) => Ok("current"),
        Err(e) => match e.split_once(": ").map(|(code, _)| code) {
            Some(
                "ANCHOR_STALE"
                | "ANCHOR_MISMATCH"
                | "RESEARCH_CITATION_STALE"
                | "RESEARCH_EVIDENCE_SCOPE"
                | "EVIDENCE_NOT_FOUND"
                | "FILE_NOT_FOUND",
            ) => Ok("historical"),
            Some("INDEX_DISABLED" | "INDEX_INVALID" | "ACCESS_DENIED" | "INVALID_FILE") => {
                Ok("unverifiable")
            }
            _ => Err(e),
        },
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Confirm {
    id: String,
    expected_version: i64,
    conclusion: String,
}

impl Store {
    pub(crate) fn save_research_run(&self, id: &str, draft: &Draft) -> Result<()> {
        let payload = serde_json::to_string(draft).map_err(|_| invalid())?;
        if payload.len() > 131072 {
            return Err(err("RESEARCH_HISTORY_LIMIT", "研究记录过大"));
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        projects::project(&tx, &draft.search.project_id)?;
        let count: i64 = tx
            .query_row("SELECT count(*) FROM research_runs", [], |r| r.get(0))
            .map_err(sql_err)?;
        if count >= MAX_RUNS {
            return Err(err("RESEARCH_HISTORY_LIMIT", "已达到研究记录保存上限"));
        }
        tx.execute(
            "INSERT INTO research_runs VALUES(?,?,?,?,NULL,NULL)",
            params![id, draft.search.project_id, draft.generated_at, payload],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)
    }

    pub(crate) fn research_run_get(&self, id: &str) -> Result<Value> {
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let (draft, conclusion, confirmed_at) = read_run(&tx, id)?;
        let mut result = draft.preview()?;
        result["id"] = json!(id);
        result["sourceStatus"] = json!(source_status(self, &draft)?);
        result["version"] = json!(if confirmed_at.is_some() { 2 } else { 1 });
        result["confirmation"] = match confirmed_at {
            Some(time) => json!({"conclusion":conclusion,"confirmedAt":time}),
            None => Value::Null,
        };
        tx.commit().map_err(sql_err)?;
        Ok(result)
    }

    pub(crate) fn research_run_confirm(&self, value: &Value) -> Result<Value> {
        let request: Confirm =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let conclusion = request.conclusion.trim();
        if !valid_conclusion(conclusion) {
            return Err(err("INVALID_INPUT", "请输入有效的确认结论"));
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let (draft, _, confirmed_at) = read_run(&tx, &request.id)?;
        if request.expected_version != 1 || confirmed_at.is_some() {
            return Err(err("VERSION_CONFLICT", "研究记录已确认，请刷新"));
        }
        if source_status(self, &draft)? != "current" {
            return Err(err(
                "RESEARCH_CITATION_STALE",
                "来源已变化或无法核验，请重新运行研究",
            ));
        }
        let time = now().max(draft.generated_at);
        tx.execute(
            "UPDATE research_runs SET conclusion=?,confirmed_at=? WHERE id=?",
            params![conclusion, time, request.id],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        Ok(
            json!({"id":request.id,"version":2,"confirmation":{"conclusion":conclusion,"confirmedAt":time}}),
        )
    }

    pub(crate) fn research_run_list(&self, value: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Page {
            project_id: String,
            #[serde(default)]
            offset: u32,
        }
        let page: Page =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        projects::project(&tx, &page.project_id)?;
        let total: i64 = tx
            .query_row(
                "SELECT count(*) FROM research_runs WHERE project_id=?",
                [&page.project_id],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        let runs = {
            let mut statement = tx.prepare(
                "SELECT id,generated_at,json_extract(draft_json,'$.search.question'),
                        json_extract(draft_json,'$.model'),confirmed_at IS NOT NULL
                 FROM research_runs WHERE project_id=? ORDER BY generated_at DESC,id LIMIT 50 OFFSET ?"
            ).map_err(sql_err)?;
            let rows = statement.query_map(params![page.project_id,page.offset], |r| Ok(json!({
                "id":r.get::<_,String>(0)?,"generatedAt":r.get::<_,i64>(1)?,
                "question":r.get::<_,String>(2)?,"model":r.get::<_,String>(3)?,"confirmed":r.get::<_,bool>(4)?,
            }))).map_err(sql_err)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(sql_err)?
        };
        tx.commit().map_err(sql_err)?;
        Ok(json!({"runs":runs,"total":total}))
    }
}

fn read_run(conn: &Connection, id: &str) -> Result<(Draft, Option<String>, Option<i64>)> {
    let (payload, conclusion, time): (String, _, _) = conn
        .query_row(
            "SELECT draft_json,conclusion,confirmed_at FROM research_runs WHERE id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("RESEARCH_RUN_NOT_FOUND", "研究记录不存在"))?;
    Ok((
        serde_json::from_str(&payload).map_err(|_| invalid())?,
        conclusion,
        time,
    ))
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    crate::branches::storage::drop_schema(conn);
    conn.execute_batch("DROP TABLE IF EXISTS preference_feedback; DROP TABLE IF EXISTS preference_scopes; DELETE FROM schema_migrations WHERE version=19;").unwrap();
    conn.execute_batch("DROP TABLE research_runs; DELETE FROM schema_migrations WHERE version=18;")
        .unwrap();
}

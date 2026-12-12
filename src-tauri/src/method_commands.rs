//! Main-window requests for the method library and project checklists.
use super::{storage, MethodDefinition, MethodRun, StepResult};
use crate::{
    db::Store,
    model::{err, sql_err, Result},
};
use rusqlite::{params, Connection};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Value};

const PAGE_SIZE: usize = 50;

fn parse<T: DeserializeOwned>(input: &Value) -> Result<T> {
    serde_json::from_value(input.clone()).map_err(|e| err("INVALID_INPUT", e))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Page {
    #[serde(default)]
    offset: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectPage {
    project_id: String,
    #[serde(default)]
    offset: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GetTemplate {
    template_id: String,
    version: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateTemplate {
    definition: MethodDefinition,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReviseTemplate {
    template_id: String,
    expected_version: u64,
    definition: MethodDefinition,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GetRun {
    project_id: String,
    run_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartRun {
    project_id: String,
    template_id: String,
    version: u64,
    selected_steps: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RecordStep {
    project_id: String,
    run_id: String,
    expected_revision: u64,
    step_id: String,
    change: StepChange,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum StepChange {
    Complete { result: StepResult },
    Reopen {},
}

fn list_templates(conn: &Connection, page: Page) -> Result<Value> {
    let mut stmt = conn.prepare(
        "SELECT t.template_id,t.version,json_extract(t.snapshot_json,'$.definition.title')
         FROM (SELECT template_id,MAX(version) AS version FROM method_template_versions GROUP BY template_id) head
         JOIN method_template_versions t USING(template_id,version)
         ORDER BY t.template_id LIMIT ? OFFSET ?",
    ).map_err(sql_err)?;
    let mut templates = stmt.query_map(params![PAGE_SIZE + 1,page.offset], |r| {
        Ok(json!({"templateId":r.get::<_, String>(0)?,"version":r.get::<_, u64>(1)?,"title":r.get::<_, String>(2)?}))
    }).map_err(sql_err)?.collect::<rusqlite::Result<Vec<_>>>().map_err(sql_err)?;
    let more = templates.len() > PAGE_SIZE;
    templates.truncate(PAGE_SIZE);
    Ok(json!({"templates":templates,"more":more}))
}

fn list_runs(conn: &Connection, page: ProjectPage) -> Result<Value> {
    storage::project_scope(conn, &page.project_id, false)?;
    let mut stmt = conn
        .prepare(
            "SELECT id,template_id,template_version,revision,created_at,
                json_extract(snapshot_json,'$.template.definition.title'),
                json_array_length(snapshot_json,'$.selectedSteps'),
                (SELECT COUNT(*) FROM json_each(snapshot_json,'$.results'))
         FROM method_runs WHERE project_id=? ORDER BY created_at DESC,id LIMIT ? OFFSET ?",
        )
        .map_err(sql_err)?;
    let mut runs = stmt
        .query_map(params![page.project_id, PAGE_SIZE + 1, page.offset], |r| {
            Ok(json!({
                "id":r.get::<_, String>(0)?,"templateId":r.get::<_, String>(1)?,
                "templateVersion":r.get::<_, u64>(2)?,"revision":r.get::<_, u64>(3)?,
                "createdAt":r.get::<_, i64>(4)?,"title":r.get::<_, String>(5)?,
                "stepCount":r.get::<_, u64>(6)?,"completedStepCount":r.get::<_, u64>(7)?,
            }))
        })
        .map_err(sql_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql_err)?;
    let more = runs.len() > PAGE_SIZE;
    runs.truncate(PAGE_SIZE);
    Ok(json!({"runs":runs,"more":more}))
}

fn run_response(run: MethodRun) -> Value {
    json!({"complete":run.is_complete(),"run":run})
}

impl Store {
    pub(crate) fn method_command(&mut self, action: &str, input: &Value) -> Result<Value> {
        match action {
            "methods.templates.list" => list_templates(&self.conn, parse(input)?),
            "methods.templates.get" => {
                let q: GetTemplate = parse(input)?;
                Ok(json!({"template":storage::load_version(&self.conn,&q.template_id,q.version)?}))
            }
            "methods.templates.create" => {
                let q: CreateTemplate = parse(input)?;
                Ok(json!({"template":self.create_method(q.definition)?}))
            }
            "methods.templates.revise" => {
                let q: ReviseTemplate = parse(input)?;
                Ok(
                    json!({"template":self.revise_method(&q.template_id,q.expected_version,q.definition)?}),
                )
            }
            "methods.runs.list" | "methods.runs.get" => {
                let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
                let value = if action == "methods.runs.list" {
                    list_runs(&tx, parse(input)?)?
                } else {
                    let q: GetRun = parse(input)?;
                    storage::project_scope(&tx, &q.project_id, false)?;
                    run_response(storage::load_run(&tx, &q.project_id, &q.run_id)?)
                };
                tx.commit().map_err(sql_err)?;
                Ok(value)
            }
            "methods.runs.start" => {
                let q: StartRun = parse(input)?;
                Ok(run_response(self.start_method_run(
                    &q.project_id,
                    &q.template_id,
                    q.version,
                    &q.selected_steps,
                )?))
            }
            "methods.runs.setStepResult" => {
                let q: RecordStep = parse(input)?;
                let result = match q.change {
                    StepChange::Complete { result } => Some(result),
                    StepChange::Reopen {} => None,
                };
                Ok(run_response(self.record_method_step(
                    &q.project_id,
                    &q.run_id,
                    q.expected_revision,
                    &q.step_id,
                    result,
                )?))
            }
            _ => Err(err("UNKNOWN_ACTION", action)),
        }
    }
}

#[cfg(test)]
#[path = "method_commands_tests.rs"]
mod tests;

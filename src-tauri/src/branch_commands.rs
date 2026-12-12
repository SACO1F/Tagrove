//! Desktop request and response shapes for scheme branches.
use super::{
    diff,
    merge::{Confirmation, Selection},
    storage::{self, CreateFrom, DecisionChange, Edit},
    Branch, Material, Origin, Status,
};
use crate::{
    db::Store,
    model::{err, sql_err, Result},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn parse<T: DeserializeOwned>(input: &Value) -> Result<T> {
    serde_json::from_value(input.clone()).map_err(|e| err("INVALID_INPUT", e))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct List {
    project_id: String,
    board_id: String,
    #[serde(default)]
    offset: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Get {
    branch_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Create {
    name: String,
    from: Source,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Source {
    Board {
        project_id: String,
        expected_project_version: i64,
        board_id: String,
        expected_board_version: u64,
        materials: BTreeSet<String>,
    },
    Fork {
        parent_id: String,
        expected_version: u64,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Metadata {
    branch_id: String,
    expected_version: u64,
    name: String,
    status: Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Modify {
    branch_id: String,
    expected_version: u64,
    board: Option<BoardChanges>,
    materials: Option<BTreeMap<String, Material>>,
    references: Option<BTreeSet<String>>,
    decision: Option<DecisionChange>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BoardChanges {
    board_id: String,
    expected_version: u64,
    changes: Vec<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Pair {
    source_id: String,
    target_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Merge {
    source_id: String,
    target_id: String,
    selection: Selection,
    confirmation: Option<Confirmation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Undo {
    branch_id: String,
    expected_version: u64,
    operation_id: String,
}

fn list(conn: &Connection, q: List) -> Result<Value> {
    let scope: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM boards WHERE id=? AND project_id=?)",
            params![q.board_id, q.project_id],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if !scope {
        return Err(err("BRANCH_SCOPE", "研究板不在当前项目"));
    }
    let mut stmt = conn.prepare("SELECT id,name,state,version FROM branches WHERE board_id=? AND project_id=? ORDER BY name COLLATE NOCASE,id LIMIT 101 OFFSET ?").map_err(sql_err)?;
    let mut rows = stmt.query_map(params![q.board_id, q.project_id, q.offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"status":r.get::<_,String>(2)?,"version":r.get::<_,u64>(3)?}))).map_err(sql_err)?.collect::<rusqlite::Result<Vec<_>>>().map_err(sql_err)?;
    let more = rows.len() > 100;
    rows.truncate(100);
    Ok(json!({"branches": rows, "more":more}))
}

fn detail(conn: &Connection, branch: &Branch) -> Result<Value> {
    let parent = match &branch.baseline().0 {
        Origin::Fork { parent } => Some(json!({"id":parent.id,"version":parent.version})),
        Origin::Board { .. } => None,
    };
    let operation: Option<String> = conn.query_row("SELECT id FROM branch_operations WHERE branch_id=? AND entity_version=? AND source_branch_id IS NOT NULL", params![branch.id(), branch.version()], |r| r.get(0)).optional().map_err(sql_err)?;
    let mut files = BTreeMap::new();
    let mut stmt = conn
        .prepare_cached("SELECT name,status,removed_at FROM files WHERE id=?")
        .map_err(sql_err)?;
    for id in branch.state().records.materials.keys() {
        let row = stmt
            .query_row([id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            })
            .optional()
            .map_err(sql_err)?;
        if let Some((name, status, removed)) = row {
            files.insert(
                id,
                json!({"name":name,"available":status=="available" && removed.is_none()}),
            );
        }
    }
    Ok(
        json!({"branch":{"id":branch.id(),"name":branch.name(),"version":branch.version(),"status":branch.status(),"state":branch.state(),"parent":parent,"undoOperationId":operation,"files":files}}),
    )
}

impl Store {
    pub(crate) fn branch_command(&mut self, action: &str, input: &Value) -> Result<Value> {
        let branch = match action {
            "branches.list" => return list(&self.conn, parse(input)?),
            "branches.get" => {
                let q: Get = parse(input)?;
                let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
                let value = detail(&tx, &storage::load(&tx, &q.branch_id)?)?;
                tx.commit().map_err(sql_err)?;
                return Ok(value);
            }
            "branches.create" => {
                let q: Create = parse(input)?;
                let from = match &q.from {
                    Source::Board {
                        project_id,
                        expected_project_version,
                        board_id,
                        expected_board_version,
                        materials,
                    } => CreateFrom::Board {
                        project_id,
                        expected_project_version: *expected_project_version,
                        board_id,
                        expected_board_version: *expected_board_version,
                        materials,
                    },
                    Source::Fork {
                        parent_id,
                        expected_version,
                    } => CreateFrom::Fork {
                        parent_id,
                        expected_version: *expected_version,
                    },
                };
                self.create_branch(q.name, from)?
            }
            "branches.update" => {
                let q: Metadata = parse(input)?;
                self.set_branch_metadata(&q.branch_id, q.expected_version, q.name, q.status)?
            }
            "branches.edit" => {
                let q: Modify = parse(input)?;
                let board = q
                    .board
                    .map(|b| serde_json::to_vec(&b))
                    .transpose()
                    .map_err(|e| err("INVALID_INPUT", e))?;
                self.edit_branch(
                    &q.branch_id,
                    q.expected_version,
                    Edit {
                        board_changes: board.as_deref(),
                        materials: q.materials,
                        references: q.references.as_ref(),
                        decision: q.decision,
                    },
                )?
            }
            "branches.compare" => {
                let q: Pair = parse(input)?;
                let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
                let source = storage::load(&tx, &q.source_id)?;
                let target = storage::load(&tx, &q.target_id)?;
                let result = diff::compare(&source, &target)?;
                let value = json!({"basis":result.base,"source":source.state(),"target":target.state(),"sourceVersion":source.version(),"targetVersion":target.version(),"differences":result.differences});
                tx.commit().map_err(sql_err)?;
                return Ok(value);
            }
            "branches.merge.preview" => {
                let q: Merge = parse(input)?;
                let preview =
                    self.preview_branch_merge(&q.source_id, &q.target_id, &q.selection)?;
                return serde_json::to_value(preview).map_err(|e| err("INTERNAL_ERROR", e));
            }
            "branches.merge.commit" => {
                let q: Merge = parse(input)?;
                let confirmation = q
                    .confirmation
                    .ok_or_else(|| err("INVALID_INPUT", "请先预览合并"))?;
                self.commit_branch_merge(&q.source_id, &q.target_id, &q.selection, &confirmation)?
                    .branch
            }
            "branches.merge.undo" => {
                let q: Undo = parse(input)?;
                self.undo_branch_merge(&q.branch_id, q.expected_version, &q.operation_id)?
                    .branch
            }
            _ => return Err(err("UNKNOWN_ACTION", action)),
        };
        detail(&self.conn, &branch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branches::storage::tests::{add_picture, fixture, new_node};

    #[test]
    fn desktop_payloads_create_edit_compare_merge_and_undo_with_scoped_versions() {
        let (d, mut store, project, board) = fixture();
        let (file, reference) = add_picture(&mut store, d.path(), &project);
        let mut create = |name: &str| {
            store.branch_command("branches.create", &json!({"name":name,"from":{"kind":"board","projectId":project,"expectedProjectVersion":2,"boardId":board,"expectedBoardVersion":1,"materials":[file]}})).unwrap()["branch"]["id"].as_str().unwrap().to_owned()
        };
        let from = create("源方案");
        let target = create("目标方案");
        let node = format!("{from}/1/{}", crate::model::id());
        let change = new_node(&node, json!({"kind":"reference","referenceId":reference}));
        let input = json!({"branchId":from,"expectedVersion":1,"board":{"boardId":board,"expectedVersion":1,"changes":[change]},"references":[reference],"decision":{"op":"create","explanation":"采用遮阳","reason":"避免直晒","links":[{"kind":"material","id":file},{"kind":"reference","id":reference}]}});
        let applied = store.branch_command("branches.edit", &input).unwrap();
        assert_eq!(applied["branch"]["version"], 2);
        assert_eq!(
            applied["branch"]["state"]["board"]["nodes"][&node]["content"]["referenceId"],
            reference
        );
        assert!(store
            .branch_command("branches.edit", &input)
            .unwrap_err()
            .starts_with("BRANCH_CONFLICT:"));
        let pair = json!({"sourceId":from,"targetId":target});
        let result = store.branch_command("branches.compare", &pair).unwrap();
        assert_eq!(result["sourceVersion"], 2);
        assert_eq!(result["differences"].as_array().unwrap().len(), 3);
        let mut request = json!({"sourceId":from,"targetId":target,"selection":{"takeSource":[{"kind":"node","id":node}],"ungroup":[]}});
        let missing = store
            .branch_command("branches.merge.preview", &request)
            .unwrap();
        assert_eq!(missing["missing"][0]["required"]["id"], reference);
        request["selection"]["takeSource"]
            .as_array_mut()
            .unwrap()
            .push(json!({"kind":"reference","id":reference}));
        let ready = store
            .branch_command("branches.merge.preview", &request)
            .unwrap();
        request["confirmation"] = ready["confirmation"].clone();
        let merged = store
            .branch_command("branches.merge.commit", &request)
            .unwrap();
        assert_eq!(merged["branch"]["state"], ready["after"]);
        let undo = json!({"branchId":target,"expectedVersion":merged["branch"]["version"],"operationId":merged["branch"]["undoOperationId"]});
        let undone = store.branch_command("branches.merge.undo", &undo).unwrap();
        assert_eq!(undone["branch"]["state"]["board"]["nodes"], json!({}));
        assert!(undone["branch"]["undoOperationId"].is_null());
        assert!(store
            .branch_command(
                "branches.list",
                &json!({"boardId":board,"projectId":"wrong"})
            )
            .unwrap_err()
            .starts_with("BRANCH_SCOPE:"));
    }
}

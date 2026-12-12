//! Portable branch snapshots. Only selected heads and the captured ancestor revisions travel.
use super::{storage, Baseline, Origin, Revision, State, Status};
use crate::{
    boards,
    decisions::Link,
    model::{err, id, now, sql_err, Result},
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) const MAX_SELECTED: usize = 100;
pub(crate) const SNAPSHOT_BUDGET: usize = 24 * 1024 * 1024;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Graph {
    pub project: String,
    pub branches: BTreeMap<String, Head>,
    pub baselines: BTreeMap<String, Base>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Head {
    pub name: String,
    pub status: Status,
    pub selected: bool,
    pub version: u64,
    pub base: String,
    pub state: State,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Base {
    parent: Option<Parent>,
    state: State,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Parent {
    id: String,
    version: u64,
}

fn bad(message: impl std::fmt::Display) -> String {
    err("INVALID_PACKAGE", message)
}

fn charge(budget: &mut usize, state: &State) -> Result<()> {
    *budget = budget
        .checked_sub(storage::encode(state)?.len())
        .ok_or_else(|| err("TRANSFER_LIMIT", "方案快照超过单包容量"))?;
    Ok(())
}

fn include_base(
    graph: &mut Graph,
    conn: &Connection,
    base: &Baseline,
    budget: &mut usize,
) -> Result<String> {
    let key = match &base.0 {
        Origin::Board { id, .. } => id.clone(),
        Origin::Fork { parent } => storage::fork_identity(&parent.id, parent.version),
    };
    if graph.baselines.contains_key(&key) {
        return Ok(key);
    }
    let parent = match &base.0 {
        Origin::Board { .. } => None,
        Origin::Fork { parent } => {
            include_head(graph, conn, parent, false, budget)?;
            Some(Parent {
                id: parent.id.clone(),
                version: parent.version,
            })
        }
    };
    charge(budget, base.state())?;
    graph.baselines.insert(
        key.clone(),
        Base {
            parent,
            state: base.state().clone(),
        },
    );
    Ok(key)
}

fn include_head(
    graph: &mut Graph,
    conn: &Connection,
    revision: &Revision,
    selected: bool,
    budget: &mut usize,
) -> Result<()> {
    if graph
        .branches
        .get(&revision.id)
        .is_some_and(|head| head.selected || (!selected && head.version >= revision.version))
    {
        return Ok(());
    }
    let base = include_base(graph, conn, &revision.baseline, budget)?;
    if let Some(replaced) = graph.branches.get(&revision.id) {
        *budget += storage::encode(&replaced.state)?.len();
    }
    charge(budget, &revision.state)?;
    let (name, state): (String, String) = conn
        .query_row(
            "SELECT name,state FROM branches WHERE id=?",
            [&revision.id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(sql_err)?;
    let status = match state.as_str() {
        "active" => Status::Active,
        "archived" => Status::Archived,
        _ => return Err(bad("方案状态无效")),
    };
    graph.branches.insert(
        revision.id.clone(),
        Head {
            name,
            status,
            selected,
            version: revision.version,
            base,
            state: (*revision.state).clone(),
        },
    );
    Ok(())
}

pub(crate) fn collect(
    conn: &Connection,
    ids: &BTreeSet<String>,
) -> Result<BTreeMap<String, Graph>> {
    if ids.is_empty() || ids.len() > MAX_SELECTED {
        return Err(err("TRANSFER_LIMIT", "请选择 1 至 100 个方案分支"));
    }
    let mut result = BTreeMap::new();
    let mut budget = SNAPSHOT_BUDGET;
    for id in ids {
        boards::id(id)?;
        let branch = storage::load(conn, id)?;
        let project = &branch.state().board.project_id;
        let graph = result.entry(project.clone()).or_insert_with(|| Graph {
            project: project.clone(),
            branches: BTreeMap::new(),
            baselines: BTreeMap::new(),
        });
        include_head(graph, conn, &branch.head, true, &mut budget)?;
    }
    Ok(result)
}

impl Graph {
    pub(crate) fn states(&self) -> impl Iterator<Item = &State> {
        self.branches
            .values()
            .map(|head| &head.state)
            .chain(self.baselines.values().map(|base| &base.state))
    }

    pub(crate) fn validate(&self, budget: &mut usize) -> Result<()> {
        boards::id(&self.project).map_err(bad)?;
        let selected = self.branches.values().filter(|head| head.selected).count();
        let limit = selected * super::MAX_BRANCH_DEPTH;
        if !(1..=MAX_SELECTED).contains(&selected)
            || self.branches.len() > limit
            || self.baselines.len() > limit
        {
            return Err(bad("方案选择或基准数量无效"));
        }
        for state in self.states() {
            state.validate().map_err(bad)?;
            if state.board.project_id != self.project {
                return Err(bad("方案快照不属于包内项目"));
            }
            charge(budget, state).map_err(bad)?;
        }
        let mut used_heads = BTreeSet::new();
        let mut used_bases = BTreeSet::new();
        let mut required_versions = BTreeMap::<&String, u64>::new();
        for (id, head) in &self.branches {
            boards::id(id).map_err(bad)?;
            boards::version(head.version).map_err(bad)?;
            boards::title(&head.name).map_err(bad)?;
            if !head.selected {
                continue;
            }
            let mut visited = BTreeSet::new();
            let (mut id, mut head) = (id, head);
            loop {
                if visited.len() >= super::MAX_BRANCH_DEPTH || !visited.insert(id) {
                    return Err(bad("方案父关系循环或超限"));
                }
                used_heads.insert(id);
                let base = self
                    .baselines
                    .get(&head.base)
                    .ok_or_else(|| bad("方案缺少基准"))?;
                used_bases.insert(&head.base);
                if head.state.board.id != base.state.board.id
                    || head.state.board.version < base.state.board.version
                    || (head.version == 1 && head.state != base.state)
                {
                    return Err(bad("方案与其创建基准不一致"));
                }
                match &base.parent {
                    None => {
                        if storage::root_identity(&storage::encode(&base.state)?) != head.base {
                            return Err(bad("方案根基准校验失败"));
                        }
                        break;
                    }
                    Some(p) => {
                        let ancestor = self.branches.get(&p.id).ok_or_else(|| bad("缺少父分支"))?;
                        boards::version(p.version).map_err(bad)?;
                        if ancestor.state.board.id != head.state.board.id
                            || ancestor.version < p.version
                            || (ancestor.version == p.version && ancestor.state != base.state)
                            || self
                                .baselines
                                .get(&ancestor.base)
                                .is_none_or(|parent_base| {
                                    base.state.board.version < parent_base.state.board.version
                                })
                            || storage::fork_identity(&p.id, p.version) != head.base
                        {
                            return Err(bad("父分支版本或基准无效"));
                        }
                        let required = required_versions.entry(&p.id).or_default();
                        *required = (*required).max(p.version);
                        id = &p.id;
                        head = ancestor;
                    }
                }
            }
        }
        if used_heads.len() != self.branches.len() || used_bases.len() != self.baselines.len() {
            return Err(bad("资料包含未选择且无需用于基准的方案"));
        }
        if self
            .branches
            .iter()
            .any(|(id, head)| !head.selected && required_versions.get(id) != Some(&head.version))
        {
            return Err(bad("未选择的父分支只能携带派生所需版本"));
        }
        Ok(())
    }

    /// Import within the package transaction. The new board is the anchor for these snapshots.
    pub(crate) fn import(
        &self,
        conn: &Connection,
        project: &str,
        boards: &BTreeMap<String, String>,
        branches: &BTreeMap<String, String>,
        files: &BTreeMap<String, String>,
        refs: &BTreeMap<String, String>,
    ) -> Result<()> {
        let mut titles = BTreeMap::new();
        for base in self.baselines.values().filter(|base| base.parent.is_none()) {
            titles
                .entry(&base.state.board.id)
                .or_insert(&base.state.board.title);
        }
        let time = now();
        for (sender, title) in titles {
            let board =
                boards::Snapshot::empty(boards[sender].clone(), project.into(), title.clone())?;
            conn.execute(
                "INSERT INTO boards VALUES(?,?,?,?,?,?)",
                params![board.id, project, board.title, 1, time, time],
            )
            .map_err(sql_err)?;
            crate::boards_history::append(conn, "create", None, &board, None)?;
        }
        let mut base_keys = BTreeMap::new();
        for (key, base) in &self.baselines {
            let state = remap(&base.state, project, boards, files, refs)?;
            let raw = storage::encode(&state)?;
            let parent = base.parent.as_ref().map(|p| (&branches[&p.id], p.version));
            let local = parent.map_or_else(
                || storage::root_identity(&raw),
                |(id, v)| storage::fork_identity(id, v),
            );
            conn.execute(
                "INSERT INTO branch_baselines VALUES(?,?,?,?,?,?)",
                params![
                    local,
                    project,
                    state.board.id,
                    parent.map(|p| p.0),
                    parent.map(|p| p.1),
                    raw
                ],
            )
            .map_err(sql_err)?;
            base_keys.insert(key, local);
        }
        for (sender, head) in &self.branches {
            let state = remap(&head.state, project, boards, files, refs)?;
            conn.execute(
                "INSERT INTO branches VALUES(?,?,?,?,?,?,?,?)",
                params![
                    branches[sender],
                    project,
                    state.board.id,
                    base_keys[&head.base],
                    head.name,
                    storage::state_name(head.status),
                    head.version,
                    storage::encode(&state)?
                ],
            )
            .map_err(sql_err)?;
        }
        Ok(())
    }
}

fn remap(
    input: &State,
    project: &str,
    boards: &BTreeMap<String, String>,
    files: &BTreeMap<String, String>,
    refs: &BTreeMap<String, String>,
) -> Result<State> {
    let mut state = input.clone();
    state.board.id = boards[&input.board.id].clone();
    state.board.project_id = project.into();
    for node in state.board.nodes.values_mut() {
        if let boards::Content::Reference { reference_id } = &mut node.content {
            *reference_id = refs[reference_id].clone();
        }
    }
    state.records.materials = input
        .records
        .materials
        .iter()
        .map(|(id, value)| (files[id].clone(), value.clone()))
        .collect();
    state.records.references = input
        .records
        .references
        .iter()
        .map(|(id, value)| (refs[id].clone(), value.clone()))
        .collect();
    for decision in state.records.decisions.values_mut() {
        decision.links = decision
            .links
            .iter()
            .map(|link| match link {
                Link::Material(id) => Link::Material(files[id].clone()),
                Link::Reference(id) => Link::Reference(refs[id].clone()),
            })
            .collect();
    }
    state.validate().map_err(bad)?;
    Ok(state)
}

pub(crate) fn allocate(ids: impl IntoIterator<Item = String>) -> BTreeMap<String, String> {
    ids.into_iter().map(|key| (key, id())).collect()
}

#[cfg(test)]
#[path = "branch_handoff_tests.rs"]
mod tests;

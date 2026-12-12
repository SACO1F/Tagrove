//! The preview is a deterministic function of two branch heads and explicit choices.
use super::{
    diff::{self, Object},
    Branch, Revision, State, Status,
};
use crate::{
    boards::{self, Content},
    decisions::Link,
    model::{err, Result},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) const MAX_SELECTION: usize = 1
    + super::MAX_MATERIALS * 2
    + super::MAX_REFERENCES * 2
    + crate::decisions::MAX_DECISIONS * 2
    + boards::MAX_NODES * 2
    + boards::MAX_EDGES * 2;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Selection {
    pub take_source: BTreeSet<Object>,
    pub ungroup: BTreeSet<String>,
}

impl Selection {
    pub(super) fn validate(&self) -> Result<()> {
        if self.take_source.len() > MAX_SELECTION
            || self.ungroup.len() > boards::MAX_NODES
            || self.take_source.is_empty()
        {
            return Err(err("BRANCH_SELECTION", "合并选择为空或超限"));
        }
        for object in &self.take_source {
            match object {
                Object::BoardTitle => {}
                Object::Material(id)
                | Object::Node(id)
                | Object::Edge(id)
                | Object::Reference(id)
                | Object::Decision(id) => boards::id(id)?,
            }
        }
        for id in &self.ungroup {
            boards::id(id)?;
            if self.take_source.contains(&Object::Node(id.clone())) {
                return Err(err("BRANCH_SELECTION", "卡片只可选择一次"));
            }
        }
        Ok(())
    }

    pub(super) fn objects(&self) -> BTreeSet<Object> {
        self.take_source
            .iter()
            .cloned()
            .chain(self.ungroup.iter().cloned().map(Object::Node))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub(crate) struct MissingDependency {
    pub object: Object,
    pub required: Object,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Confirmation {
    pub source_version: u64,
    pub target_version: u64,
    pub fingerprint: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Preview {
    pub objects: BTreeSet<Object>,
    pub missing: BTreeSet<MissingDependency>,
    #[serde(serialize_with = "serialize_state")]
    pub after: Option<Arc<State>>,
    pub confirmation: Option<Confirmation>,
}

fn serialize_state<S: serde::Serializer>(
    state: &Option<Arc<State>>,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    state.as_deref().serialize(serializer)
}

fn take<T: Clone>(target: &mut BTreeMap<String, T>, source: &BTreeMap<String, T>, id: &str) {
    if let Some(record) = source.get(id) {
        target.insert(id.into(), record.clone());
    } else {
        target.remove(id);
    }
}

pub(super) fn require_editable(branch: &Branch) -> Result<()> {
    if branch.status() == Status::Archived {
        return Err(err("BRANCH_ARCHIVED", "请恢复分支后再合并或撤回"));
    }
    Ok(())
}

pub(super) fn plan(
    source: &Branch,
    target: &Branch,
    selection: &Selection,
) -> Result<(Preview, Option<Branch>)> {
    if source.id() == target.id() {
        return Err(err("BRANCH_SCOPE", "请选择两个不同的方案分支"));
    }
    require_editable(source)?;
    require_editable(target)?;
    selection.validate()?;
    let comparison = diff::compare(source, target)?;
    let available: BTreeSet<_> = comparison
        .differences
        .iter()
        .filter(|d| d.source.is_some() && !d.same_result)
        .map(|d| &d.object)
        .collect();
    if selection
        .take_source
        .iter()
        .any(|object| !available.contains(object))
    {
        return Err(err(
            "BRANCH_SELECTION",
            "选择包含已一致或没有源方变化的对象",
        ));
    }

    let source_state = source.state();
    let mut candidate = target.state().clone();
    for object in &selection.take_source {
        match object {
            Object::BoardTitle => candidate.board.title = source_state.board.title.clone(),
            Object::Material(id) => take(
                &mut candidate.records.materials,
                &source_state.records.materials,
                id,
            ),
            Object::Node(id) => take(&mut candidate.board.nodes, &source_state.board.nodes, id),
            Object::Edge(id) => take(&mut candidate.board.edges, &source_state.board.edges, id),
            Object::Reference(id) => take(
                &mut candidate.records.references,
                &source_state.records.references,
                id,
            ),
            Object::Decision(id) => take(
                &mut candidate.records.decisions,
                &source_state.records.decisions,
                id,
            ),
        }
    }
    let objects = selection.objects();
    for id in &selection.ungroup {
        let node = candidate
            .board
            .nodes
            .get(id)
            .ok_or_else(|| err("BRANCH_SELECTION", "待解组卡片不存在"))?;
        let group = node
            .parent_id
            .as_ref()
            .filter(|group| !candidate.board.nodes.contains_key(*group));
        if group.is_none_or(|group| !selection.take_source.contains(&Object::Node(group.clone()))) {
            return Err(err(
                "BRANCH_SELECTION",
                "解组须对应本次删除的父组，且卡片只选择一次",
            ));
        }
        candidate
            .board
            .nodes
            .get_mut(id)
            .expect("node checked above")
            .parent_id = None;
    }

    let missing = dependencies(&candidate);
    if !missing.is_empty() {
        return Ok((
            Preview {
                objects,
                missing,
                after: None,
                confirmation: None,
            },
            None,
        ));
    }
    let candidate = rebase(target.state(), candidate)?;
    let after = next_head(target, candidate)?;
    // Accept only changes whose immediate compensation fits the same snapshot/version limits.
    after.next_version()?;
    rebase(after.state(), target.state().clone())?;
    let data = serde_json::to_vec(&(
        "branch-merge-v1",
        &comparison.basis,
        comparison.base,
        source.id(),
        source.version(),
        source_state,
        target.id(),
        target.version(),
        target.state(),
        selection,
        &objects,
        after.state(),
    ))
    .map_err(|e| err("BRANCH_INVALID", e))?;
    let confirmation = Confirmation {
        source_version: source.version(),
        target_version: target.version(),
        fingerprint: format!("{:x}", Sha256::digest(data)),
    };
    Ok((
        Preview {
            objects,
            missing,
            after: Some(Arc::clone(&after.head.state)),
            confirmation: Some(confirmation),
        },
        Some(after),
    ))
}

fn dependencies(state: &State) -> BTreeSet<MissingDependency> {
    let mut missing = BTreeSet::new();
    let mut require = |object, required| {
        missing.insert(MissingDependency { object, required });
    };
    for (id, node) in &state.board.nodes {
        if let Some(parent) = &node.parent_id {
            if !state
                .board
                .nodes
                .get(parent)
                .is_some_and(|node| matches!(node.content, Content::Group { .. }))
            {
                require(Object::Node(id.clone()), Object::Node(parent.clone()));
            }
        }
        if let Content::Reference { reference_id } = &node.content {
            if !state.records.references.contains_key(reference_id) {
                require(
                    Object::Node(id.clone()),
                    Object::Reference(reference_id.clone()),
                );
            }
        }
    }
    for (id, edge) in &state.board.edges {
        for endpoint in [&edge.source, &edge.target] {
            if !state.board.nodes.contains_key(endpoint) {
                require(Object::Edge(id.clone()), Object::Node(endpoint.clone()));
            }
        }
    }
    for (id, decision) in &state.records.decisions {
        for link in &decision.links {
            let required = match link {
                Link::Material(id) if !state.records.materials.contains_key(id) => {
                    Object::Material(id.clone())
                }
                Link::Reference(id) if !state.records.references.contains_key(id) => {
                    Object::Reference(id.clone())
                }
                _ => continue,
            };
            require(Object::Decision(id.clone()), required);
        }
    }
    missing
}

pub(super) fn next_head(target: &Branch, state: State) -> Result<Branch> {
    Ok(Branch {
        head: Revision {
            version: target.next_version()?,
            state: Arc::new(state),
            ..target.head.clone()
        },
        ..target.clone()
    })
}

fn next(version: u64) -> Result<u64> {
    // Inputs already passed snapshot validation, so addition cannot overflow u64.
    boards::version(version + 1)?;
    Ok(version + 1)
}

/// Use the same versioning for a merge and its compensating change.
pub(super) fn rebase(current: &State, mut desired: State) -> Result<State> {
    if (current.board.id.as_str(), current.board.project_id.as_str())
        != (desired.board.id.as_str(), desired.board.project_id.as_str())
    {
        return Err(err("BRANCH_SCOPE", "合并快照不属于当前研究板"));
    }
    for (id, node) in &desired.board.nodes {
        if let Some(old) = current.board.nodes.get(id) {
            boards::validate_node_source(old, node)?;
        }
    }
    rebase_versions(&current.board.nodes, &mut desired.board.nodes, |node| {
        &mut node.version
    })?;
    rebase_versions(&current.board.edges, &mut desired.board.edges, |edge| {
        &mut edge.version
    })?;
    rebase_versions(
        &current.records.decisions,
        &mut desired.records.decisions,
        |record| &mut record.version,
    )?;
    desired.board.version = current.board.version;
    if desired.board != current.board {
        desired.board.version = next(current.board.version)?;
    }
    desired.validate()?;
    Ok(desired)
}

fn rebase_versions<T: Clone + PartialEq>(
    current: &BTreeMap<String, T>,
    desired: &mut BTreeMap<String, T>,
    version: fn(&mut T) -> &mut u64,
) -> Result<()> {
    for (id, value) in desired {
        let imported_version = *version(value);
        if let Some(old) = current.get(id) {
            if *value == *old {
                continue;
            }
            let target_version = *version(&mut old.clone());
            *version(value) = target_version;
            if *value == *old {
                continue;
            }
            *version(value) = next(target_version.max(imported_version))?;
        } else {
            *version(value) = next(imported_version)?;
        }
    }
    Ok(())
}

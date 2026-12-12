use super::{common_base, Basis, Branch, Material, Reference, State};
use crate::{
    boards::{Edge, Node},
    decisions::Decision,
    model::{err, Result},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Object {
    BoardTitle,
    Material(String),
    Node(String),
    Edge(String),
    Reference(String),
    Decision(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Field {
    Existence,
    Title,
    Intent,
    Judgment,
    Content,
    X,
    Y,
    Width,
    Height,
    Parent,
    Source,
    Target,
    Relation,
    Label,
    CapturedReference,
    Explanation,
    Reason,
    Links,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "fields", rename_all = "camelCase")]
pub(crate) enum Change {
    Added,
    Removed,
    Modified(Vec<Field>),
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Difference {
    pub object: Object,
    pub source: Option<Change>,
    pub target: Option<Change>,
    pub same_result: bool,
    pub conflicts: Vec<Field>,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Comparison<'a> {
    pub basis: Basis<'a>,
    pub base: &'a State,
    pub differences: Vec<Difference>,
}

/// Compare business fields; board, node, edge and decision edit versions are counters.
/// Records remain whole objects when later used as choices, even with disjoint field edits.
pub(crate) fn compare<'a>(source: &'a Branch, target: &'a Branch) -> Result<Comparison<'a>> {
    let s = source.state();
    let t = target.state();
    if s.board.project_id != t.board.project_id || s.board.id != t.board.id {
        return Err(err("BRANCH_SCOPE", "仅支持比较同一项目、同一研究板的分支"));
    }
    let (basis, base) = common_base(source, target)?;
    Ok(Comparison {
        basis,
        base,
        differences: differences(base, s, t),
    })
}

pub(super) fn changed_objects(before: &State, after: &State) -> BTreeSet<Object> {
    differences(before, after, before)
        .into_iter()
        .map(|diff| diff.object)
        .collect()
}

fn differences(base: &State, s: &State, t: &State) -> Vec<Difference> {
    let mut differences = Vec::new();
    differences.extend(compare_item(
        (
            Some(&base.board.title),
            Some(&s.board.title),
            Some(&t.board.title),
        ),
        Object::BoardTitle,
        |a, b| fields([(Field::Title, a != b)]),
    ));
    compare_maps(
        &mut differences,
        (
            &base.records.materials,
            &s.records.materials,
            &t.records.materials,
        ),
        Object::Material,
        material_fields,
    );
    compare_maps(
        &mut differences,
        (&base.board.nodes, &s.board.nodes, &t.board.nodes),
        Object::Node,
        node_fields,
    );
    compare_maps(
        &mut differences,
        (&base.board.edges, &s.board.edges, &t.board.edges),
        Object::Edge,
        edge_fields,
    );
    compare_maps(
        &mut differences,
        (
            &base.records.references,
            &s.records.references,
            &t.records.references,
        ),
        Object::Reference,
        reference_fields,
    );
    compare_maps(
        &mut differences,
        (
            &base.records.decisions,
            &s.records.decisions,
            &t.records.decisions,
        ),
        Object::Decision,
        decision_fields,
    );
    differences
}

fn compare_maps<T>(
    out: &mut Vec<Difference>,
    (base, source, target): (
        &BTreeMap<String, T>,
        &BTreeMap<String, T>,
        &BTreeMap<String, T>,
    ),
    object: fn(String) -> Object,
    changed: fn(&T, &T) -> Vec<Field>,
) {
    let ids: BTreeSet<_> = base
        .keys()
        .chain(source.keys())
        .chain(target.keys())
        .collect();
    for id in ids {
        out.extend(compare_item(
            (base.get(id), source.get(id), target.get(id)),
            object(id.clone()),
            changed,
        ));
    }
}

fn compare_item<T>(
    (base, source, target): (Option<&T>, Option<&T>, Option<&T>),
    object: Object,
    changed: fn(&T, &T) -> Vec<Field>,
) -> Option<Difference> {
    let delta = |current| match (base, current) {
        (None, None) => None,
        (None, Some(_)) => Some(Change::Added),
        (Some(_), None) => Some(Change::Removed),
        (Some(a), Some(b)) => {
            let fields = changed(a, b);
            (!fields.is_empty()).then_some(Change::Modified(fields))
        }
    };
    let source_change = delta(source);
    let target_change = delta(target);
    if source_change.is_none() && target_change.is_none() {
        return None;
    }
    let (same_result, conflicts) = match (&source_change, &target_change, source, target) {
        (Some(Change::Added), Some(Change::Added), Some(a), Some(b)) => {
            let different = changed(a, b);
            (different.is_empty(), different)
        }
        (Some(Change::Modified(left)), Some(Change::Modified(right)), Some(a), Some(b)) => {
            let different = changed(a, b);
            let agree = different.is_empty();
            let conflicts = different
                .into_iter()
                .filter(|field| left.contains(field) && right.contains(field))
                .collect();
            (agree, conflicts)
        }
        (Some(Change::Removed), Some(Change::Removed), None, None) => (true, Vec::new()),
        (Some(Change::Removed), Some(Change::Modified(_)), _, _)
        | (Some(Change::Modified(_)), Some(Change::Removed), _, _) => {
            (false, vec![Field::Existence])
        }
        _ => (false, Vec::new()),
    };
    Some(Difference {
        object,
        source: source_change,
        target: target_change,
        same_result,
        conflicts,
    })
}

fn fields<const N: usize>(checks: [(Field, bool); N]) -> Vec<Field> {
    checks
        .into_iter()
        .filter_map(|(field, changed)| changed.then_some(field))
        .collect()
}

fn material_fields(a: &Material, b: &Material) -> Vec<Field> {
    fields([
        (Field::Intent, a.intent != b.intent),
        (Field::Judgment, a.judgment != b.judgment),
    ])
}

fn node_fields(a: &Node, b: &Node) -> Vec<Field> {
    fields([
        (Field::Content, a.content != b.content),
        (Field::X, a.x != b.x),
        (Field::Y, a.y != b.y),
        (Field::Width, a.width != b.width),
        (Field::Height, a.height != b.height),
        (Field::Parent, a.parent_id != b.parent_id),
    ])
}

fn edge_fields(a: &Edge, b: &Edge) -> Vec<Field> {
    fields([
        (Field::Source, a.source != b.source),
        (Field::Target, a.target != b.target),
        (Field::Relation, a.relation != b.relation),
        (Field::Label, a.label != b.label),
    ])
}

fn reference_fields(a: &Reference, b: &Reference) -> Vec<Field> {
    fields([(Field::CapturedReference, a != b)])
}

fn decision_fields(a: &Decision, b: &Decision) -> Vec<Field> {
    fields([
        (Field::Explanation, a.explanation != b.explanation),
        (Field::Reason, a.reason != b.reason),
        (Field::Links, a.links != b.links),
    ])
}

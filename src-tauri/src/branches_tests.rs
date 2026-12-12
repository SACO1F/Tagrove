use super::{
    diff::{compare, Change, Field, Object},
    *,
};
use crate::boards::{Edge, Node, Relation};
use serde_json::{json, Value};
use std::collections::BTreeSet;

fn node(id: &str, content: Content, parent_id: Option<&str>) -> Node {
    Node {
        id: id.into(),
        version: 1,
        x: 0.,
        y: 0.,
        width: 240.,
        height: 120.,
        parent_id: parent_id.map(str::to_owned),
        content,
    }
}

fn fixture(project: &str) -> State {
    let mut board = Snapshot::empty("board".into(), project.into(), "场地方案".into()).unwrap();
    let group = node(
        "group",
        Content::Group {
            title: "依据".into(),
        },
        None,
    );
    let text = node(
        "text",
        Content::Text {
            text: "遮阳".into(),
        },
        Some("group"),
    );
    let reference = node(
        "quote",
        Content::Reference {
            reference_id: "ref".into(),
        },
        None,
    );
    board.nodes = [group, text, reference]
        .into_iter()
        .map(|node| (node.id.clone(), node))
        .collect();
    board.edges.insert(
        "edge".into(),
        Edge {
            id: "edge".into(),
            version: 1,
            source: "quote".into(),
            target: "text".into(),
            relation: Relation::Supports,
            label: "依据".into(),
        },
    );
    let mut records = Records::default();
    records.materials.insert(
        "file".into(),
        Material {
            intent: "入口".into(),
            judgment: Judgment::Reference,
        },
    );
    records.references.insert(
        "ref".into(),
        Reference {
            version: 5,
            summary: "现场日照记录".into(),
        },
    );
    records.decisions.insert(
        "decision".into(),
        Decision {
            version: 1,
            explanation: "采用长廊".into(),
            reason: "西侧朝阳".into(),
            links: BTreeSet::from([Link::Material("file".into()), Link::Reference("ref".into())]),
        },
    );
    State { board, records }
}

fn branch(id: &str, base: &Arc<Baseline>) -> Branch {
    Branch::create(id.into(), id.into(), Arc::clone(base)).unwrap()
}

fn pair() -> (Branch, Branch) {
    let base = Baseline::from_board("baseline".into(), fixture("project")).unwrap();
    (branch("left", &base), branch("right", &base))
}

fn edit(branch: &Branch, changes: Value, records: Records) -> Result<Branch> {
    let board = &branch.state().board;
    let request =
        json!({"boardId": board.id, "expectedVersion": board.version, "changes": changes});
    branch.update(
        branch.version(),
        Some(&serde_json::to_vec(&request).unwrap()),
        records,
    )
}

fn edit_position(branch: &Branch, x: f64, y: f64) -> Branch {
    let mut node = branch.state().board.nodes["text"].clone();
    node.x = x;
    node.y = y;
    node.version += 1;
    let changes = json!([{"op":"putNode", "expectedVersion":node.version-1, "node":node}]);
    edit(branch, changes, branch.state().records.clone()).unwrap()
}

#[test]
fn same_initial_state_and_one_sided_edits_preserve_the_baseline_and_identities() {
    let (left, right) = pair();
    assert!(compare(&left, &right).unwrap().differences.is_empty());
    let mut records = left.state().records.clone();
    records.materials.get_mut("file").unwrap().judgment = Judgment::Adopted;
    let decision = records.decisions.get_mut("decision").unwrap();
    decision.reason = "避开下午西晒".into();
    decision.version += 1;
    let left = left.update(left.version(), None, records).unwrap();
    let left = edit_position(&left, 10., 0.);

    let result = compare(&left, &right).unwrap();
    assert_eq!(result.basis, Basis::Board("baseline"));
    assert_eq!(result.base, left.baseline().state());
    assert_eq!(result.base, right.state());
    assert_eq!(left.state().board.nodes["text"].id, "text");
    assert_eq!(
        left.state().board.edges["edge"],
        right.state().board.edges["edge"]
    );
    assert_eq!(
        left.state().records.references["ref"],
        right.state().records.references["ref"]
    );
    assert_eq!(
        left.state().records.materials["file"].judgment,
        Judgment::Adopted
    );
    assert_eq!(
        right.state().records.materials["file"].judgment,
        Judgment::Reference
    );
    assert_eq!(
        result
            .differences
            .iter()
            .map(|entry| (&entry.object, &entry.source))
            .collect::<Vec<_>>(),
        vec![
            (
                &Object::Material("file".into()),
                &Some(Change::Modified(vec![Field::Judgment]))
            ),
            (
                &Object::Node("text".into()),
                &Some(Change::Modified(vec![Field::X]))
            ),
            (
                &Object::Decision("decision".into()),
                &Some(Change::Modified(vec![Field::Reason]))
            ),
        ]
    );
    assert!(result
        .differences
        .iter()
        .all(|entry| entry.target.is_none() && entry.conflicts.is_empty()));
}

#[test]
fn equal_changes_ignore_edit_counters_and_differences_report_only_overlapping_fields() {
    let (left, right) = pair();
    let left = edit_position(&left, 10., 0.);
    let right = edit_position(&edit_position(&right, 20., 0.), 10., 0.);
    let agreed = compare(&left, &right).unwrap();
    assert!(agreed.differences[0].same_result);
    assert!(agreed.differences[0].conflicts.is_empty());

    let other_x = edit_position(&right, 20., 10.);
    let conflict = compare(&left, &other_x).unwrap();
    assert_eq!(
        conflict.differences[0].source,
        Some(Change::Modified(vec![Field::X]))
    );
    assert_eq!(
        conflict.differences[0].target,
        Some(Change::Modified(vec![Field::X, Field::Y]))
    );
    assert_eq!(conflict.differences[0].conflicts, vec![Field::X]);

    let other_y = edit_position(&right, 0., 10.);
    let disjoint = compare(&left, &other_y).unwrap();
    assert_eq!(disjoint.differences.len(), 1);
    assert!(!disjoint.differences[0].same_result);
    assert!(disjoint.differences[0].conflicts.is_empty());
}

#[test]
fn delete_versus_edit_conflicts_and_independent_additions_keep_distinct_ids() {
    let (left, right) = pair();
    let remove = json!([
        {"op":"removeNode", "expectedVersion":1, "id":"text"},
        {"op":"removeEdge", "expectedVersion":1, "id":"edge"}
    ]);
    let removed = edit(&left, remove.clone(), left.state().records.clone()).unwrap();
    let both_removed = edit(&right, remove, right.state().records.clone()).unwrap();
    assert!(compare(&removed, &both_removed)
        .unwrap()
        .differences
        .iter()
        .all(|entry| entry.same_result));
    let moved = edit_position(&right, 10., 0.);
    let diff = compare(&removed, &moved).unwrap();
    assert_eq!(diff.differences[0].source, Some(Change::Removed));
    assert_eq!(diff.differences[0].conflicts, vec![Field::Existence]);
    let reverse = compare(&moved, &removed).unwrap();
    assert_eq!(reverse.differences[0].target, Some(Change::Removed));
    assert_eq!(reverse.differences[0].conflicts, vec![Field::Existence]);

    let add = |branch: &Branch, id: &str| {
        let extra = node(
            id,
            Content::Text {
                text: "相同文本".into(),
            },
            None,
        );
        edit(
            branch,
            json!([{"op":"putNode", "expectedVersion":0, "node":extra}]),
            branch.state().records.clone(),
        )
        .unwrap()
    };
    let left = add(&left, "z");
    let right = add(&right, "a");
    let result = compare(&left, &right).unwrap();
    assert_eq!(result, compare(&left, &right).unwrap());
    assert_eq!(result.differences[0].object, Object::Node("a".into()));
    assert_eq!(result.differences[0].target, Some(Change::Added));
    assert_eq!(result.differences[1].object, Object::Node("z".into()));
    assert_eq!(result.differences[1].source, Some(Change::Added));
}

#[test]
fn branch_comparison_can_use_a_parent_revision_captured_at_fork() {
    let (parent, _) = pair();
    let before = edit_position(&parent, 10., 0.);
    let early = before.fork("early".into(), "早方案".into()).unwrap();
    let grandchild = early.fork("grandchild".into(), "子方案".into()).unwrap();
    let after = edit_position(&before, 20., 0.);
    let late = after.fork("late".into(), "晚方案".into()).unwrap();
    for (a, b) in [(&early, &after), (&late, &early), (&grandchild, &late)] {
        let diff = compare(a, b).unwrap();
        assert_eq!(
            diff.basis,
            Basis::Branch {
                id: "left",
                version: before.version()
            }
        );
        assert_eq!(diff.base, before.state());
        assert_eq!(diff.differences.len(), 1);
    }
    assert_eq!(early.baseline().state().board.nodes["text"].x, 10.);
    assert!(grandchild.fork("left".into(), "重复".into()).is_err());
}

#[test]
fn comparison_rejects_foreign_scope_and_unproven_or_inconsistent_history() {
    let (left, _) = pair();
    let create =
        |id: &str, state| branch("other", &Baseline::from_board(id.into(), state).unwrap());
    let foreign = create("baseline", fixture("foreign"));
    assert!(compare(&left, &foreign)
        .unwrap_err()
        .starts_with("BRANCH_SCOPE:"));
    let mut other_board = fixture("project");
    other_board.board.id = "other-board".into();
    assert!(compare(&left, &create("baseline", other_board))
        .unwrap_err()
        .starts_with("BRANCH_SCOPE:"));
    let unrelated = create("different-root", fixture("project"));
    assert!(compare(&left, &unrelated)
        .unwrap_err()
        .starts_with("BRANCH_BASE:"));
    let mut changed = fixture("project");
    changed.board.title = "同一个基准 ID 下的不同数据".into();
    assert!(compare(&left, &create("baseline", changed))
        .unwrap_err()
        .starts_with("BRANCH_BASE:"));
    let stale_left = edit_position(&left, 10., 0.);
    let divergent_left = edit_position(&left, 20., 0.);
    assert!(compare(&stale_left, &divergent_left)
        .unwrap_err()
        .starts_with("BRANCH_BASE:"));
}

#[test]
fn rejects_dangling_edge_group_reference_and_decision_links() {
    let (left, _) = pair();
    for id in ["group", "text"] {
        let changes = json!([{"op":"removeNode", "expectedVersion":1, "id":id}]);
        assert!(edit(&left, changes, left.state().records.clone())
            .unwrap_err()
            .starts_with("BOARD_INVALID:"));
    }
    let mut records = left.state().records.clone();
    records.materials.remove("file");
    assert!(left
        .update(left.version(), None, records)
        .unwrap_err()
        .contains("资料 file"));
    let mut records = left.state().records.clone();
    records.references.remove("ref");
    assert!(left
        .update(left.version(), None, records)
        .unwrap_err()
        .contains("引用 ref"));
    let mut records = left.state().records.clone();
    records
        .decisions
        .get_mut("decision")
        .unwrap()
        .links
        .insert(Link::Reference("absent".into()));
    assert!(left
        .update(left.version(), None, records)
        .unwrap_err()
        .contains("引用 absent"));
    assert_eq!(left.state(), left.baseline().state());
}

#[test]
fn stale_and_missing_external_sources_keep_historical_reference_and_remain_editable() {
    let (left, right) = pair();
    for availability in [
        Availability::Current,
        Availability::NeedsReview,
        Availability::SourceMissing,
        Availability::ReferenceMissing,
        Availability::Unverifiable,
    ] {
        let view = left.state().reference_view("ref", availability).unwrap();
        assert_eq!(view.captured.version, 5);
        assert_eq!(view.captured.summary, "现场日照记录");
        assert_eq!(view.availability, availability);
    }
    let mut node = left.state().board.nodes["quote"].clone();
    node.x = 80.;
    node.version += 1;
    let left = edit(
        &left,
        json!([{"op":"putNode", "expectedVersion":1, "node":node}]),
        left.state().records.clone(),
    )
    .unwrap();
    let diff = compare(&left, &right).unwrap();
    assert_eq!(diff.differences.len(), 1);
    assert_eq!(diff.differences[0].object, Object::Node("quote".into()));
    node.content = Content::Reference {
        reference_id: "other".into(),
    };
    node.version += 1;
    let mut records = left.state().records.clone();
    records.references.insert(
        "other".into(),
        Reference {
            version: 1,
            summary: "其他来源".into(),
        },
    );
    assert!(edit(
        &left,
        json!([{"op":"putNode", "expectedVersion":2, "node":node}]),
        records
    )
    .unwrap_err()
    .starts_with("BOARD_SOURCE:"));
}

#[test]
fn compares_board_title_group_membership_edge_relation_and_captured_reference() {
    let (left, right) = pair();
    let mut text = left.state().board.nodes["text"].clone();
    text.parent_id = None;
    text.version += 1;
    let mut edge = left.state().board.edges["edge"].clone();
    edge.relation = Relation::Contrasts;
    edge.version += 1;
    let mut records = left.state().records.clone();
    records.references.get_mut("ref").unwrap().version += 1;
    let left = edit(
        &left,
        json!([
            {"op":"rename", "title":"南侧入口"},
            {"op":"putNode", "expectedVersion":1, "node":text},
            {"op":"putEdge", "expectedVersion":1, "edge":edge}
        ]),
        records,
    )
    .unwrap();
    let result = compare(&left, &right).unwrap();
    let expected = [
        (Object::BoardTitle, Field::Title),
        (Object::Node("text".into()), Field::Parent),
        (Object::Edge("edge".into()), Field::Relation),
        (Object::Reference("ref".into()), Field::CapturedReference),
    ];
    assert_eq!(result.differences.len(), expected.len());
    for (entry, (object, field)) in result.differences.iter().zip(expected) {
        assert_eq!(entry.object, object);
        assert_eq!(entry.source, Some(Change::Modified(vec![field])));
    }
}

#[test]
fn archive_restore_and_edit_versions_guard_copies_independently() {
    let (left, right) = pair();
    let mut records = left.state().records.clone();
    records.decisions.get_mut("decision").unwrap().reason = "版本未更新".into();
    assert!(left
        .update(left.version(), None, records.clone())
        .unwrap_err()
        .starts_with("BRANCH_CONFLICT:"));
    records.decisions.get_mut("decision").unwrap().version += 1;
    let archived = left
        .set_metadata(left.version(), "left".into(), Status::Archived)
        .unwrap();
    assert!(archived
        .update(left.version(), None, records.clone())
        .unwrap_err()
        .starts_with("BRANCH_CONFLICT:"));
    assert!(archived
        .update(archived.version(), None, records.clone())
        .unwrap_err()
        .starts_with("BRANCH_ARCHIVED:"));
    assert!(compare(&archived, &right).unwrap().differences.is_empty());
    let restored = archived
        .set_metadata(archived.version(), "left".into(), Status::Active)
        .unwrap();
    let updated = restored.update(restored.version(), None, records).unwrap();
    assert_eq!(updated.version(), restored.version() + 1);
    assert_eq!(updated.state().records.decisions["decision"].version, 2);
    assert_eq!(
        updated.baseline().state().records.decisions["decision"].version,
        1
    );
}

#[test]
fn count_byte_and_lineage_limits_reject_excess_without_committing() {
    let (left, _) = pair();
    let mut records = left.state().records.clone();
    records.materials = (0..=MAX_MATERIALS)
        .map(|i| {
            (
                i.to_string(),
                Material {
                    intent: String::new(),
                    judgment: Judgment::Reference,
                },
            )
        })
        .collect();
    assert!(left
        .update(left.version(), None, records)
        .unwrap_err()
        .starts_with("BRANCH_LIMIT:"));
    let mut records = left.state().records.clone();
    for i in 0..24 {
        records.materials.insert(
            i.to_string(),
            Material {
                intent: "\n".repeat(16 * 1024),
                judgment: Judgment::Reference,
            },
        );
    }
    assert!(left.update(left.version(), None, records.clone()).is_ok());
    for i in 24..70 {
        records.materials.insert(
            i.to_string(),
            Material {
                intent: "\n".repeat(16 * 1024),
                judgment: Judgment::Reference,
            },
        );
    }
    assert!(left
        .update(left.version(), None, records)
        .unwrap_err()
        .contains("分支快照内容超限"));
    let mut records = left.state().records.clone();
    for i in 0..20 {
        records.decisions.insert(
            i.to_string(),
            Decision {
                version: 1,
                explanation: "\n".repeat(4095) + "x",
                reason: "\\".repeat(4096),
                links: BTreeSet::from([Link::Material("file".into())]),
            },
        );
    }
    assert!(left
        .update(left.version(), None, records)
        .unwrap_err()
        .contains("取舍内容超限"));
    assert_eq!(left.version(), 1);
    let mut deep = left;
    for i in 1..MAX_BRANCH_DEPTH {
        deep = deep.fork(i.to_string(), "子方案".into()).unwrap();
    }
    assert!(deep
        .fork("excess".into(), "过深".into())
        .unwrap_err()
        .starts_with("BRANCH_LIMIT:"));
}

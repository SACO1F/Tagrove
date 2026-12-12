use super::*;
use crate::branches::{
    diff::{self, Object},
    merge::MissingDependency,
    storage::{
        tests::{self, add_picture, board_request, create, fixture, new_node},
        DecisionChange, Edit,
    },
    Judgment, Material, Status,
};
use crate::decisions::Link;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

fn select(objects: impl IntoIterator<Item = Object>) -> Selection {
    Selection {
        take_source: objects.into_iter().collect(),
        ungroup: BTreeSet::new(),
    }
}

fn edit_board(store: &mut Store, branch: &Branch, changes: Value) -> Branch {
    let request = board_request(branch, changes);
    store
        .edit_branch(
            branch.id(),
            branch.version(),
            Edit {
                board_changes: Some(&request),
                ..Edit::default()
            },
        )
        .unwrap()
}

fn confirm(store: &Store, source: &Branch, target: &Branch, selection: &Selection) -> Confirmation {
    store
        .preview_branch_merge(source.id(), target.id(), selection)
        .unwrap()
        .confirmation
        .unwrap()
}

fn merge(store: &mut Store, source: &Branch, target: &Branch, selection: &Selection) -> Applied {
    let expected = confirm(store, source, target, selection);
    store
        .commit_branch_merge(source.id(), target.id(), selection, &expected)
        .unwrap()
}

fn operation_count(store: &Store) -> i64 {
    store
        .conn
        .query_row("SELECT count(*) FROM branch_operations", [], |row| {
            row.get(0)
        })
        .unwrap()
}

#[test]
fn selected_merge_leaves_other_changes_available_and_can_be_undone_after_restore() {
    let (d, mut store, project, board) = fixture();
    let source = create(&mut store, &project, &board, &[]);
    let target = create(&mut store, &project, &board, &[]);
    let node = source.new_board_entity_id();
    let source = edit_board(
        &mut store,
        &source,
        json!([
            new_node(&node, json!({"kind":"text","text":"采用露台"})), {"op":"rename","title":"源方标题"}
        ]),
    );
    let selected = select([Object::Node(node.clone())]);
    let preview = store
        .preview_branch_merge(source.id(), target.id(), &selected)
        .unwrap();
    assert_eq!(
        preview.after.as_ref().unwrap().board.title,
        target.state().board.title
    );
    let expected = confirm(&store, &source, &target, &selected);
    assert_eq!(expected, confirm(&store, &source, &target, &selected));
    let applied = store
        .commit_branch_merge(source.id(), target.id(), &selected, &expected)
        .unwrap();
    assert_eq!(
        applied.branch.state().board.title,
        target.state().board.title
    );
    assert_eq!(applied.branch.state().board.nodes[&node].id, node);
    assert_eq!(applied.branch.version(), target.version() + 1);
    assert_eq!(store.load_branch(source.id()).unwrap(), source);
    assert_eq!(applied.branch.baseline().state(), target.baseline().state());
    assert!(
        confirm(
            &store,
            &source,
            &applied.branch,
            &select([Object::BoardTitle])
        )
        .fingerprint
            != expected.fingerprint
    );
    assert!(store
        .commit_branch_merge(source.id(), target.id(), &selected, &expected)
        .unwrap_err()
        .starts_with("BRANCH_MERGE_CONFLICT:"));
    assert_eq!(operation_count(&store), 1);

    let backup = d.path().join("merge.sqtagbackup");
    store.export_backup(&backup).unwrap();
    let mut recovered = Store::open(&d.path().join("receiver")).unwrap();
    recovered.restore_backup(&backup).unwrap();
    let root = recovered.root.clone();
    drop(recovered);
    let mut recovered = Store::open(&root).unwrap();
    assert_eq!(recovered.load_branch(target.id()).unwrap(), applied.branch);
    let undone = recovered
        .undo_branch_merge(target.id(), applied.branch.version(), &applied.operation_id)
        .unwrap();
    assert_eq!(undone.branch.version(), applied.branch.version() + 1);
    assert!(undone.branch.state().board.nodes.is_empty());
    assert_eq!(operation_count(&recovered), 2);
    assert!(recovered
        .undo_branch_merge(target.id(), undone.branch.version(), &applied.operation_id)
        .unwrap_err()
        .starts_with("BRANCH_UNDO_CONFLICT:"));
    assert!(recovered
        .undo_branch_merge(target.id(), undone.branch.version(), &undone.operation_id)
        .unwrap_err()
        .starts_with("BRANCH_UNDO_CONFLICT:"));
    recovered.validate().unwrap();
    drop(recovered);
    let recovered = Store::open(&root).unwrap();
    assert_eq!(recovered.load_branch(target.id()).unwrap(), undone.branch);
    assert_eq!(operation_count(&recovered), 2);
}

#[test]
fn preview_lists_endpoints_parents_and_evidence_without_implicitly_selecting_them() {
    let (d, mut store, project, board) = fixture();
    let (file, reference) = add_picture(&mut store, d.path(), &project);
    let source = create(&mut store, &project, &board, &[]);
    let target = create(&mut store, &project, &board, &[]);
    let group = source.new_board_entity_id();
    let card = source.new_board_entity_id();
    let endpoint = source.new_board_entity_id();
    let edge = source.new_board_entity_id();
    let mut child = new_node(&card, json!({"kind":"reference","referenceId":reference}));
    child["node"]["parentId"] = json!(group);
    let request = board_request(
        &source,
        json!([
            new_node(&group, json!({"kind":"group","title":"采光依据"})), child,
            new_node(&endpoint, json!({"kind":"text","text":"基点"})),
            {"op":"putEdge","expectedVersion":0,"edge":{"id":edge,"version":1,"source":card,"target":endpoint,"relation":"supports","label":""}}
        ]),
    );
    let source = store
        .edit_branch(
            source.id(),
            source.version(),
            Edit {
                board_changes: Some(&request),
                materials: Some(BTreeMap::from([(
                    file.clone(),
                    Material {
                        intent: "日照".into(),
                        judgment: Judgment::Adopted,
                    },
                )])),
                references: Some(&BTreeSet::from([reference.clone()])),
                decision: Some(DecisionChange::Create {
                    explanation: "采用挑檐".into(),
                    reason: "下午日照".into(),
                    links: BTreeSet::from([
                        Link::Material(file.clone()),
                        Link::Reference(reference.clone()),
                    ]),
                }),
            },
        )
        .unwrap();
    let decision = source
        .state()
        .records
        .decisions
        .keys()
        .next()
        .unwrap()
        .clone();
    let selected = select([
        Object::Node(card.clone()),
        Object::Edge(edge.clone()),
        Object::Decision(decision.clone()),
    ]);
    let preview = store
        .preview_branch_merge(source.id(), target.id(), &selected)
        .unwrap();
    assert!(preview.confirmation.is_none());
    assert!(preview.after.is_none());
    assert_eq!(preview.objects, selected.take_source);
    assert_eq!(
        preview.missing,
        BTreeSet::from([
            MissingDependency {
                object: Object::Node(card.clone()),
                required: Object::Node(group.clone())
            },
            MissingDependency {
                object: Object::Node(card),
                required: Object::Reference(reference.clone())
            },
            MissingDependency {
                object: Object::Edge(edge.clone()),
                required: Object::Node(endpoint.clone())
            },
            MissingDependency {
                object: Object::Decision(decision.clone()),
                required: Object::Material(file.clone())
            },
            MissingDependency {
                object: Object::Decision(decision),
                required: Object::Reference(reference.clone())
            },
        ])
    );
    let mut complete = selected.clone();
    complete.take_source.extend([
        Object::Node(group),
        Object::Node(endpoint),
        Object::Reference(reference),
        Object::Material(file),
    ]);
    let expected = confirm(&store, &source, &target, &complete);
    assert!(store
        .commit_branch_merge(source.id(), target.id(), &selected, &expected)
        .is_err());
    assert_eq!(store.load_branch(target.id()).unwrap(), target);
    assert_eq!(operation_count(&store), 0);
    let merged = store
        .commit_branch_merge(source.id(), target.id(), &complete, &expected)
        .unwrap();
    assert!(merged.branch.state().board.edges.contains_key(&edge));
    assert_eq!(merged.branch.state().records.decisions.len(), 1);
    store.validate().unwrap();
}

#[test]
fn removing_a_group_needs_explicit_ungroup_and_a_mixed_parent_cycle_is_refused() {
    let (_d, mut store, project, board) = fixture();
    let group = |id| new_node(id, json!({"kind":"group","title":id}));
    store
        .boards_mutate(
            "boards.apply",
            &json!({"boardId":board,"expectedVersion":1,"changes":[group("a"),group("b")]}),
        )
        .unwrap();
    let source = create(&mut store, &project, &board, &[]);
    let target = create(&mut store, &project, &board, &[]);
    let move_under = |branch: &Branch, id: &str, parent: &str| {
        let mut node = branch.state().board.nodes[id].clone();
        node.parent_id = Some(parent.into());
        node.version += 1;
        json!([{"op":"putNode","expectedVersion":1,"node":node}])
    };
    let other = edit_board(&mut store, &source, move_under(&source, "a", "b"));
    let target = edit_board(&mut store, &target, move_under(&target, "b", "a"));
    let group_choice = select([Object::Node("a".into())]);
    assert!(store
        .preview_branch_merge(other.id(), target.id(), &group_choice)
        .unwrap_err()
        .contains("循环"));

    // A separate branch with the same base deletes group a while target retained child b.
    let removal = create(&mut store, &project, &board, &[]);
    let removal = edit_board(
        &mut store,
        &removal,
        json!([{"op":"removeNode","id":"a","expectedVersion":1}]),
    );
    let blocked = store
        .preview_branch_merge(removal.id(), target.id(), &group_choice)
        .unwrap();
    assert_eq!(
        blocked.missing,
        BTreeSet::from([MissingDependency {
            object: Object::Node("b".into()),
            required: Object::Node("a".into())
        }])
    );
    let with_ungroup = Selection {
        ungroup: BTreeSet::from(["b".into()]),
        ..group_choice
    };
    let applied = merge(&mut store, &removal, &target, &with_ungroup);
    assert!(!applied.branch.state().board.nodes.contains_key("a"));
    assert_eq!(applied.branch.state().board.nodes["b"].parent_id, None);
    let undone = store
        .undo_branch_merge(target.id(), applied.branch.version(), &applied.operation_id)
        .unwrap();
    assert_eq!(
        undone.branch.state().board.nodes["b"].parent_id.as_deref(),
        Some("a")
    );
    assert!(
        undone.branch.state().board.nodes["b"].version
            > applied.branch.state().board.nodes["b"].version
    );
    store.validate().unwrap();
    store
        .conn
        .execute("DELETE FROM projects WHERE id=?", [&project])
        .unwrap();
    assert_eq!(operation_count(&store), 0);
}

#[test]
fn source_target_and_selection_changes_invalidate_confirmation_across_connections() {
    let (_d, mut store, project, board) = fixture();
    let source = create(&mut store, &project, &board, &[]);
    let target = create(&mut store, &project, &board, &[]);
    let node = source.new_board_entity_id();
    let source = edit_board(
        &mut store,
        &source,
        json!([new_node(&node, json!({"kind":"text","text":"比较"})), {"op":"rename","title":"改过的板"}]),
    );
    let title = select([Object::BoardTitle]);
    let expected = confirm(&store, &source, &target, &title);
    let mut other = Store::open(&store.root).unwrap();
    let different = select([Object::Node(node)]);
    assert!(other
        .commit_branch_merge(source.id(), target.id(), &different, &expected)
        .unwrap_err()
        .starts_with("BRANCH_MERGE_CONFLICT:"));
    let source = other
        .set_branch_metadata(
            source.id(),
            source.version(),
            "新方案名".into(),
            Status::Active,
        )
        .unwrap();
    assert!(store
        .commit_branch_merge(source.id(), target.id(), &title, &expected)
        .unwrap_err()
        .starts_with("BRANCH_MERGE_CONFLICT:"));
    let expected = confirm(&store, &source, &target, &title);
    let target = other
        .set_branch_metadata(
            target.id(),
            target.version(),
            "新目标名".into(),
            Status::Active,
        )
        .unwrap();
    assert!(store
        .commit_branch_merge(source.id(), target.id(), &title, &expected)
        .unwrap_err()
        .starts_with("BRANCH_MERGE_CONFLICT:"));
    assert_eq!(operation_count(&store), 0);
    let expected = confirm(&store, &source, &target, &title);
    let a = other
        .commit_branch_merge(source.id(), target.id(), &title, &expected)
        .unwrap();
    assert!(store
        .commit_branch_merge(source.id(), target.id(), &title, &expected)
        .unwrap_err()
        .starts_with("BRANCH_MERGE_CONFLICT:"));
    assert_eq!(store.load_branch(target.id()).unwrap(), a.branch);
    assert_eq!(operation_count(&store), 1);
}

#[test]
fn whole_object_choice_replaces_conflict_and_later_edit_or_archive_blocks_undo() {
    let (_d, mut store, project, board) = fixture();
    let card = new_node("site", json!({"kind":"text","text":"场地"}));
    store
        .boards_mutate(
            "boards.apply",
            &json!({"boardId":board,"expectedVersion":1,"changes":[card]}),
        )
        .unwrap();
    let source = create(&mut store, &project, &board, &[]);
    let target = create(&mut store, &project, &board, &[]);
    let move_to = |branch: &Branch, x, y, title| {
        let mut node = branch.state().board.nodes["site"].clone();
        node.version += 1;
        node.x = x;
        node.y = y;
        json!([{"op":"rename","title":title}, {"op":"putNode","expectedVersion":1,"node":node}])
    };
    let source = edit_board(&mut store, &source, move_to(&source, 10., 0., "源方案"));
    let target = edit_board(&mut store, &target, move_to(&target, 20., 40., "目标方案"));
    let object = Object::Node("site".into());
    let comparison = diff::compare(&source, &target).unwrap();
    let difference = comparison
        .differences
        .iter()
        .find(|entry| entry.object == object)
        .unwrap();
    assert_eq!(difference.conflicts, vec![diff::Field::X]);
    let selected = select([object]);
    let archived = store
        .set_branch_metadata(
            source.id(),
            source.version(),
            source.name().into(),
            Status::Archived,
        )
        .unwrap();
    assert!(store
        .preview_branch_merge(archived.id(), target.id(), &selected)
        .unwrap_err()
        .starts_with("BRANCH_ARCHIVED:"));
    let source = store
        .set_branch_metadata(
            archived.id(),
            archived.version(),
            archived.name().into(),
            Status::Active,
        )
        .unwrap();
    let applied = merge(&mut store, &source, &target, &selected);
    assert_eq!(applied.branch.state().board.title, "目标方案");
    let merged = &applied.branch.state().board.nodes["site"];
    assert_eq!((merged.x, merged.y), (10., 0.));
    assert_eq!(merged.version, 3);
    let after = store
        .set_branch_metadata(
            target.id(),
            applied.branch.version(),
            "改过的目标".into(),
            Status::Active,
        )
        .unwrap();
    assert!(store
        .undo_branch_merge(target.id(), after.version(), &applied.operation_id)
        .unwrap_err()
        .starts_with("BRANCH_UNDO_CONFLICT:"));
    assert!(store
        .undo_branch_merge(source.id(), source.version(), &applied.operation_id)
        .unwrap_err()
        .starts_with("BRANCH_SCOPE:"));
    assert_eq!(store.load_branch(target.id()).unwrap(), after);
}

#[test]
fn failed_journal_inserts_roll_back_merge_and_compensation() {
    let (_d, mut store, project, board) = fixture();
    let source = create(&mut store, &project, &board, &[]);
    let target = create(&mut store, &project, &board, &[]);
    let source = edit_board(
        &mut store,
        &source,
        json!([{"op":"rename","title":"采用选择"}]),
    );
    let selected = select([Object::BoardTitle]);
    let expected = confirm(&store, &source, &target, &selected);
    let trigger = "CREATE TEMP TRIGGER fail_op BEFORE INSERT ON branch_operations BEGIN SELECT RAISE(ABORT,'synthetic op failure'); END";
    store.conn.execute_batch(trigger).unwrap();
    assert!(store
        .commit_branch_merge(source.id(), target.id(), &selected, &expected)
        .unwrap_err()
        .contains("synthetic op failure"));
    assert_eq!(operation_count(&store), 0);
    assert_eq!(store.load_branch(target.id()).unwrap(), target);
    store.conn.execute_batch("DROP TRIGGER fail_op").unwrap();
    let applied = store
        .commit_branch_merge(source.id(), target.id(), &selected, &expected)
        .unwrap();
    let json: String = store
        .conn
        .query_row(
            "SELECT merge_json FROM branch_operations WHERE id=?",
            [&applied.operation_id],
            |r| r.get(0),
        )
        .unwrap();
    let mut forged: MergeData = serde_json::from_str(&json).unwrap();
    forged.selection = select([Object::Node("unrelated".into())]);
    store
        .conn
        .execute(
            "UPDATE branch_operations SET merge_json=? WHERE id=?",
            params![
                serde_json::to_string(&forged).unwrap(),
                applied.operation_id
            ],
        )
        .unwrap();
    assert!(store
        .validate()
        .unwrap_err()
        .contains("合并选择与实际变化不一致"));
    store
        .conn
        .execute(
            "UPDATE branch_operations SET merge_json=? WHERE id=?",
            params![json, applied.operation_id],
        )
        .unwrap();
    store.conn.execute_batch(trigger).unwrap();
    assert!(store
        .undo_branch_merge(target.id(), applied.branch.version(), &applied.operation_id)
        .unwrap_err()
        .contains("synthetic op failure"));
    assert_eq!(operation_count(&store), 1);
    assert_eq!(store.load_branch(target.id()).unwrap(), applied.branch);
    store.conn.execute_batch("DROP TRIGGER fail_op").unwrap();
    let undone = store
        .undo_branch_merge(target.id(), applied.branch.version(), &applied.operation_id)
        .unwrap();
    assert_eq!(operation_count(&store), 2);
    store.validate().unwrap();
    store
        .conn
        .execute(
            "UPDATE branch_operations SET before_json=after_json WHERE id=?",
            [&undone.operation_id],
        )
        .unwrap();
    assert!(store.validate().unwrap_err().starts_with("BACKUP_INVALID:"));
}

#[test]
fn upgrade_protects_schema_20_and_keeps_existing_branches() {
    let (_d, mut store, project, board) = tests::fixture();
    let branch = create(&mut store, &project, &board, &[]);
    drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 20).unwrap();
    store.validate().unwrap();
    let root = store.root.clone();
    drop(store);
    let store = Store::open(&root).unwrap();
    assert_eq!(store.load_branch(branch.id()).unwrap(), branch);
    assert_eq!(operation_count(&store), 0);
    let backup = std::fs::read_dir(root.join("backups"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("before-branch-operations-schema-v20-")
        })
        .unwrap();
    let old = Connection::open(backup).unwrap();
    assert_eq!(
        old.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        20
    );
    db::validate_database(&old).unwrap();
}

use super::*;
use crate::{
    branches::{
        diff::{compare, Object},
        merge::Selection,
        storage::{
            tests::{add_picture, board_request, create, fixture, new_node},
            CreateFrom, DecisionChange, Edit,
        },
        Branch,
    },
    db::Store,
    transfer::{export, preview_in_library, Control},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
};
use zip::{write::SimpleFileOptions, ZipArchive, ZipWriter};

fn send(store: &Store, branch: &Branch, files: &[&str], path: &Path) -> Value {
    let control = Control::default();
    let plan = store
        .transfer_plan(&json!({"branchIds":[branch.id()],"ids":files}))
        .unwrap();
    let info = plan.info.clone();
    export(plan, path, info["fingerprint"].as_str().unwrap(), &control).unwrap();
    info
}

fn receive(store: &mut Store, path: &Path, destination: &Path) -> Result<Value> {
    let control = Control::default();
    let preview = preview_in_library(path, &control, store)?;
    store.import_package(
        path,
        destination,
        preview["fingerprint"].as_str().unwrap(),
        &control,
    )
}

fn get_branch(store: &Store, name: &str) -> Branch {
    let id: String = store
        .conn
        .query_row("SELECT id FROM branches WHERE name=?", [name], |r| r.get(0))
        .unwrap();
    store.load_branch(&id).unwrap()
}

fn rows(store: &Store, table: &str) -> usize {
    store
        .conn
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn manifest(path: &Path) -> Value {
    let mut zip = ZipArchive::new(File::open(path).unwrap()).unwrap();
    serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap()
}

fn rewrite_metadata_package(path: &Path, value: &Value) {
    let content = serde_json::to_vec(value).unwrap();
    let digest = format!("{:x}", Sha256::digest(&content));
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    for (name, data) in [
        ("manifest.json", content.as_slice()),
        ("manifest.sha256", digest.as_bytes()),
    ] {
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap();
}

fn branch_with_reference(
    store: &mut Store,
    temp: &Path,
    project: &str,
    board: &str,
) -> (Branch, String, String) {
    let (file, reference) = add_picture(store, temp, project);
    let card = new_node(
        "origin-citation",
        json!({"kind":"reference","referenceId":reference}),
    );
    store
        .boards_mutate(
            "boards.apply",
            &json!({"boardId":board,"expectedVersion":1,"changes":[card]}),
        )
        .unwrap();
    let branch = create(store, project, board, &[&file]);
    let branch = store
        .edit_branch(
            branch.id(),
            branch.version(),
            Edit {
                decision: Some(DecisionChange::Create {
                    explanation: "采用挑檐".into(),
                    reason: "派生时的理由".into(),
                    links: BTreeSet::from([
                        Link::Material(file.clone()),
                        Link::Reference(reference.clone()),
                    ]),
                }),
                ..Edit::default()
            },
        )
        .unwrap();
    (branch, file, reference)
}

#[test]
fn metadata_only_package_preserves_selected_child_and_captured_parent_without_later_content() {
    let (d, mut sender, project, board) = fixture();
    let (base_parent, source_file, source_ref) =
        branch_with_reference(&mut sender, d.path(), &project, &board);
    let child = sender
        .create_branch(
            "交接子方案".into(),
            CreateFrom::Fork {
                parent_id: base_parent.id(),
                expected_version: base_parent.version(),
            },
        )
        .unwrap();
    let decision = child.state().records.decisions.keys().next().unwrap();
    let child = sender
        .edit_branch(
            child.id(),
            child.version(),
            Edit {
                decision: Some(DecisionChange::Update {
                    id: decision.clone(),
                    expected_version: 1,
                    explanation: "采用挑檐".into(),
                    reason: "子方案保留日照".into(),
                    links: BTreeSet::from([
                        Link::Reference(source_ref.clone()),
                        Link::Material(source_file.clone()),
                    ]),
                }),
                ..Edit::default()
            },
        )
        .unwrap();
    let later = board_request(
        &base_parent,
        json!([{"op":"rename","title":"PRIVATE-LATER-PARENT"}]),
    );
    sender
        .edit_branch(
            base_parent.id(),
            base_parent.version(),
            Edit {
                board_changes: Some(&later),
                ..Edit::default()
            },
        )
        .unwrap();
    let unrelated = create(&mut sender, &project, &board, &[]);
    sender
        .set_branch_metadata(
            unrelated.id(),
            unrelated.version(),
            "PRIVATE-UNSELECTED-SIBLING".into(),
            Status::Active,
        )
        .unwrap();
    fs::remove_file(d.path().join("test.png")).unwrap();
    let path = d.path().join("selected.sqtagpack");
    let info = send(&sender, &child, &[], &path);
    assert_eq!(info["selectedBranchCount"], 1);
    assert_eq!(info["ancestorBranchCount"], 1);
    assert_eq!(info["missingBranchMaterialCount"], 1);
    assert_eq!(info["unavailableBranchReferenceCount"], 1);
    let packed = manifest(&path);
    assert_eq!(packed["format"], 9);
    assert_eq!(packed["files"], json!([]));
    let text = packed.to_string();
    assert!(!text.contains("PRIVATE-LATER-PARENT"));
    assert!(!text.contains("PRIVATE-UNSELECTED-SIBLING"));
    assert!(!text.contains("branch_operations"));

    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    let destination = d.path().join("copies");
    fs::create_dir(&destination).unwrap();
    receive(&mut receiver, &path, Path::new("")).unwrap();
    assert!(fs::read_dir(&destination).unwrap().next().is_none());
    let parent = get_branch(&receiver, base_parent.name());
    let received = get_branch(&receiver, child.name());
    assert_ne!(received.id(), child.id());
    assert_ne!(received.state().board.project_id, project);
    assert_ne!(received.state().board.id, board);
    assert_eq!(parent.version(), base_parent.version());
    assert_eq!(received.baseline().state(), parent.state());
    assert_eq!(compare(&received, &parent).unwrap().differences.len(), 1);
    assert_eq!(
        received
            .state()
            .records
            .decisions
            .values()
            .next()
            .unwrap()
            .reason,
        "子方案保留日照"
    );
    let (file, _) = received
        .state()
        .records
        .materials
        .first_key_value()
        .unwrap();
    assert!(file.starts_with("missing:"));
    assert_eq!(rows(&receiver, "files"), 0);
    let (rid, captured) = received
        .state()
        .records
        .references
        .first_key_value()
        .unwrap();
    assert_ne!(rid, &source_ref);
    assert_eq!(
        (captured.version, captured.summary.as_str()),
        (1, "原始日照记录")
    );
    assert!(crate::evidence_refs::snapshot(&receiver.conn, rid).unwrap()["fileId"].is_null());
    let decision = received.state().records.decisions.values().next().unwrap();
    assert_eq!(
        decision.links,
        BTreeSet::from([Link::Material(file.clone()), Link::Reference(rid.clone())])
    );
    assert_eq!(rows(&receiver, "branch_operations"), 0);
    receiver.validate().unwrap();

    let next = d.path().join("reexport.sqtagpack");
    send(&receiver, &received, &[], &next);
    let preview = preview_in_library(&next, &Control::default(), &sender).unwrap();
    assert!(preview["originConflicts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "branch"));
    assert!(receive(&mut sender, &next, &destination)
        .unwrap_err()
        .starts_with("TRANSFER_ORIGIN_CONFLICT:"));
    let mut third = Store::open(&d.path().join("third")).unwrap();
    receive(&mut third, &next, &destination).unwrap();
    assert_eq!(
        get_branch(&third, child.name())
            .state()
            .records
            .decisions
            .values()
            .next()
            .unwrap()
            .reason,
        "子方案保留日照"
    );
    assert!(receive(&mut receiver, &path, &destination)
        .unwrap_err()
        .starts_with("PACKAGE_ALREADY_IMPORTED:"));
}

#[test]
fn including_original_remaps_evidence_and_failed_insert_rolls_back_package_and_copies() {
    let (d, mut sender, project, board) = fixture();
    let (branch, file, reference) = branch_with_reference(&mut sender, d.path(), &project, &board);
    let outside = d.path().join("outside.txt");
    fs::write(&outside, "与方案无关").unwrap();
    sender
        .add_file_with_ai(&crate::fsops::inspect(&outside).unwrap(), false)
        .unwrap();
    let outside_id: String = sender
        .conn
        .query_row("SELECT id FROM files WHERE name='outside.txt'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(sender
        .transfer_plan(&json!({"branchIds":[branch.id()],"ids":[outside_id]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_SCOPE:"));
    let path = d.path().join("original.sqtagpack");
    let info = send(&sender, &branch, &[&file], &path);
    assert_eq!(info["missingBranchMaterialCount"], 0);
    assert_eq!(info["unavailableBranchReferenceCount"], 0);
    let destination = d.path().join("copies");
    fs::create_dir(&destination).unwrap();
    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    receiver.conn.execute_batch("CREATE TEMP TRIGGER fail_branch BEFORE INSERT ON branches BEGIN SELECT RAISE(ABORT,'branch import failed'); END;").unwrap();
    assert!(receive(&mut receiver, &path, &destination)
        .unwrap_err()
        .contains("branch import failed"));
    for table in [
        "files",
        "projects",
        "boards",
        "evidence_refs",
        "branches",
        "branch_baselines",
    ] {
        assert_eq!(rows(&receiver, table), 0, "{table}");
    }
    assert!(fs::read_dir(&destination).unwrap().next().is_none());
    assert!(!receiver.root.join("transfer-state.json").exists());
    receiver
        .conn
        .execute_batch("DROP TRIGGER fail_branch")
        .unwrap();
    let import = receive(&mut receiver, &path, &destination).unwrap();
    let local_file = import["ids"][0].as_str().unwrap();
    assert_ne!(local_file, file);
    let received = get_branch(&receiver, branch.name());
    assert!(received.state().records.materials.contains_key(local_file));
    let local_ref = received
        .state()
        .records
        .references
        .first_key_value()
        .unwrap()
        .0;
    assert_ne!(local_ref, &reference);
    let saved = crate::evidence_refs::snapshot(&receiver.conn, local_ref).unwrap();
    let body: crate::evidence_refs::Body = serde_json::from_value(saved["body"].clone()).unwrap();
    assert_eq!(body.source().0, local_file);
    receiver.evidence_current(&body, true).unwrap();
    assert!(
        matches!(&received.state().board.nodes["origin-citation"].content, boards::Content::Reference { reference_id } if reference_id == local_ref)
    );
}

#[test]
fn deleted_and_absent_reference_records_keep_distinct_historical_identity() {
    let (d, mut sender, project, board) = fixture();
    let (branch, _, reference) = branch_with_reference(&mut sender, d.path(), &project, &board);
    let mut backup_cases = vec![];
    sender
        .conn
        .execute(
            "UPDATE evidence_refs SET state='deleted',version=2 WHERE id=?",
            [&reference],
        )
        .unwrap();
    let path = d.path().join("deleted.sqtagpack");
    send(&sender, &branch, &[], &path);
    backup_cases.push(("deleted", path));
    sender
        .conn
        .execute("DELETE FROM evidence_refs WHERE id=?", [&reference])
        .unwrap();
    let path = d.path().join("missing.sqtagpack");
    send(&sender, &branch, &[], &path);
    backup_cases.push(("missing", path));
    for (kind, path) in backup_cases {
        let mut receiver = Store::open(&d.path().join(kind)).unwrap();
        receive(&mut receiver, &path, d.path()).unwrap();
        let received = get_branch(&receiver, branch.name());
        let (rid, captured) = received
            .state()
            .records
            .references
            .first_key_value()
            .unwrap();
        assert_eq!(captured.version, 1);
        assert_eq!(captured.summary, "原始日照记录");
        if kind == "deleted" {
            let row = crate::evidence_refs::snapshot(&receiver.conn, rid).unwrap();
            assert_eq!(row["state"], "deleted");
            assert_eq!(row["version"], 2);
        } else {
            assert!(rid.starts_with("missing:"));
            assert_eq!(rows(&receiver, "evidence_refs"), 0);
        }
        assert!(
            matches!(&received.state().board.nodes["origin-citation"].content, boards::Content::Reference { reference_id } if reference_id == rid)
        );
    }
}

#[test]
fn modified_mapping_and_format_downgrade_are_rejected_with_valid_zip_checksums() {
    let (d, mut store, project, board) = fixture();
    let (parent, _, _) = branch_with_reference(&mut store, d.path(), &project, &board);
    let branch = store
        .create_branch(
            "打包子方案".into(),
            CreateFrom::Fork {
                parent_id: parent.id(),
                expected_version: parent.version(),
            },
        )
        .unwrap();
    let path = d.path().join("valid.sqtagpack");
    send(&store, &branch, &[], &path);
    let valid = manifest(&path);
    let mut wrong_format = valid.clone();
    wrong_format["format"] = json!(8);
    let mut unsupported = valid.clone();
    unsupported["format"] = json!(10);
    let mut wrong_map = valid.clone();
    wrong_map["projects"]["projects"][0]["scheme"]["refs"] = json!({});
    let mut excess_parent = valid.clone();
    excess_parent["projects"]["projects"][0]["scheme"]["graph"]["branches"][parent.id()]
        ["version"] = json!(parent.version() + 1);
    let mut wrong_base = valid;
    wrong_base["projects"]["projects"][0]["scheme"]["graph"]["baselines"] = json!({});
    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    for (i, invalid) in [
        wrong_format,
        unsupported,
        wrong_map,
        wrong_base,
        excess_parent,
    ]
    .into_iter()
    .enumerate()
    {
        let path = d.path().join(format!("forged-{i}.sqtagpack"));
        rewrite_metadata_package(&path, &invalid);
        let error = receive(&mut receiver, &path, d.path()).unwrap_err();
        assert!(error.starts_with("INVALID_PACKAGE:"), "{error}");
    }
    assert_eq!(rows(&receiver, "projects"), 0);
}

#[test]
fn complete_backup_keeps_merge_compensation_but_portable_package_keeps_only_current_graph() {
    let (d, mut store, project, board) = fixture();
    let source = create(&mut store, &project, &board, &[]);
    let target = store
        .create_branch(
            "接收方案".into(),
            CreateFrom::Fork {
                parent_id: source.id(),
                expected_version: source.version(),
            },
        )
        .unwrap();
    let patched = board_request(&source, json!([{"op":"rename","title":"变更"}]));
    let source = store
        .edit_branch(
            source.id(),
            source.version(),
            Edit {
                board_changes: Some(&patched),
                ..Edit::default()
            },
        )
        .unwrap();
    let selected = Selection {
        take_source: BTreeSet::from([Object::BoardTitle]),
        ..Selection::default()
    };
    let expected = store
        .preview_branch_merge(source.id(), target.id(), &selected)
        .unwrap()
        .confirmation
        .unwrap();
    let merged = store
        .commit_branch_merge(source.id(), target.id(), &selected, &expected)
        .unwrap();
    let undone = store
        .undo_branch_merge(target.id(), merged.branch.version(), &merged.operation_id)
        .unwrap();
    let target = store
        .set_branch_metadata(
            target.id(),
            undone.branch.version(),
            target.name().into(),
            Status::Archived,
        )
        .unwrap();
    let backup = d.path().join("all.sqtagbackup");
    store.export_backup(&backup).unwrap();
    let mut restored = Store::open(&d.path().join("restored")).unwrap();
    restored.restore_backup(&backup).unwrap();
    assert_eq!(restored.load_branch(target.id()).unwrap(), target);
    assert_eq!(restored.load_branch(source.id()).unwrap(), source);
    assert_eq!(rows(&restored, "branch_operations"), 2);
    restored.validate().unwrap();

    let package = d.path().join("selected.sqtagpack");
    send(&store, &target, &[], &package);
    let mut received = Store::open(&d.path().join("received")).unwrap();
    receive(&mut received, &package, d.path()).unwrap();
    assert_eq!(
        get_branch(&received, target.name()).status(),
        Status::Archived
    );
    assert_eq!(rows(&received, "branch_operations"), 0);
    assert_eq!(rows(&received, "branches"), 2);
}

use super::*;
use crate::{branches::diff::compare, fsops, model::Result};
use serde_json::{json, Value};

fn project_board(store: &mut Store, name: &str) -> (String, String) {
    let project = store
        .projects_mutate("projects.create", &json!({"name":name}))
        .unwrap();
    let project = project["project"]["id"].as_str().unwrap().to_owned();
    let board = store
        .boards_mutate(
            "boards.create",
            &json!({"projectId":project,"title":"依据"}),
        )
        .unwrap();
    (project, board["board"]["id"].as_str().unwrap().to_owned())
}

pub(in crate::branches) fn fixture() -> (tempfile::TempDir, Store, String, String) {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&temp.path().join("library")).unwrap();
    let (project, board) = project_board(&mut store, "项目");
    (temp, store, project, board)
}

pub(in crate::branches) fn create(
    store: &mut Store,
    project: &str,
    board: &str,
    materials: &[&str],
) -> Branch {
    let project_version = projects::project(&store.conn, project).unwrap()["version"]
        .as_i64()
        .unwrap();
    let board_version = crate::boards_store::load(&store.conn, board)
        .unwrap()
        .version;
    store
        .create_branch(
            "比较方案".into(),
            CreateFrom::Board {
                project_id: project,
                expected_project_version: project_version,
                board_id: board,
                expected_board_version: board_version,
                materials: &materials.iter().map(|id| id.to_string()).collect(),
            },
        )
        .unwrap()
}

fn fork(store: &mut Store, branch: &Branch) -> Result<Branch> {
    store.create_branch(
        "备选方案".into(),
        CreateFrom::Fork {
            parent_id: branch.id(),
            expected_version: branch.version(),
        },
    )
}

pub(in crate::branches) fn board_request(branch: &Branch, changes: Value) -> Vec<u8> {
    let b = &branch.state().board;
    serde_json::to_vec(&json!({"boardId":b.id,"expectedVersion":b.version,"changes":changes}))
        .unwrap()
}

fn current_schema(conn: &Connection) -> i64 {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap()
}

fn count(conn: &Connection, table: &str) -> u64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

pub(in crate::branches) fn add_picture(
    store: &mut Store,
    temp: &Path,
    project: &str,
) -> (String, String) {
    let path = temp.join("test.png");
    image::RgbImage::new(8, 8).save(&path).unwrap();
    let source = fsops::inspect(&path).unwrap();
    store.add_file_with_ai(&source, false).unwrap();
    let file: String = store
        .conn
        .query_row("SELECT id FROM files WHERE name='test.png'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let version = projects::project(&store.conn, project).unwrap()["version"].clone();
    store.projects_mutate("projects.members.put", &json!({"projectId":project,"fileId":file,"expectedVersion":version,"expectedMemberVersion":0,"intent":"场地采光","state":"reference"})).unwrap();
    let body = json!({"kind":"image","source":{"fileId":file,"revision":source.revision,"identity":source.identity},"rect":{"x":0,"y":0,"width":1,"height":1}});
    let saved = store
        .evidence_mutate(
            "evidence.create",
            &json!({"projectId":project,"body":body,"note":"原始日照记录"}),
        )
        .unwrap();
    (file, saved["ref"]["id"].as_str().unwrap().to_owned())
}

pub(in crate::branches) fn new_node(id: &str, content: Value) -> Value {
    json!({"op":"putNode","expectedVersion":0,"node":{"id":id,"version":1,"x":0.12809479875877403,"y":0,"width":240,"height":160,"parentId":null,"content":content}})
}

#[test]
fn reopens_forks_decisions_and_original_identity_through_complete_backup() {
    let (d, mut store, project, board) = fixture();
    let (file, reference) = add_picture(&mut store, d.path(), &project);
    store.boards_mutate("boards.apply", &json!({"boardId":board,"expectedVersion":1,"changes":[new_node("main-reference",json!({"kind":"reference","referenceId":reference}))]})).unwrap();
    let parent = create(&mut store, &project, &board, &[&file]);
    let node = parent.new_board_entity_id();
    let request = board_request(
        &parent,
        json!([new_node(&node, json!({"kind":"text","text":"比较采光"}))]),
    );
    let mut materials = parent.state().records.materials.clone();
    materials.get_mut(&file).unwrap().judgment = Judgment::Adopted;
    let parent = store
        .edit_branch(
            parent.id(),
            parent.version(),
            Edit {
                board_changes: Some(&request),
                materials: Some(materials),
                decision: Some(DecisionChange::Create {
                    explanation: "采用挑檐".into(),
                    reason: "下午日照强".into(),
                    links: BTreeSet::from([
                        Link::Material(file.clone()),
                        Link::Reference(reference.clone()),
                    ]),
                }),
                ..Edit::default()
            },
        )
        .unwrap();
    let child = fork(&mut store, &parent).unwrap();
    let decision = parent
        .state()
        .records
        .decisions
        .keys()
        .next()
        .unwrap()
        .clone();
    let child = store
        .edit_branch(
            child.id(),
            child.version(),
            Edit {
                decision: Some(DecisionChange::Update {
                    id: decision.clone(),
                    expected_version: 1,
                    explanation: "采用格栅".into(),
                    reason: "保留视野".into(),
                    links: BTreeSet::from([Link::Reference(reference.clone())]),
                }),
                ..Edit::default()
            },
        )
        .unwrap();
    let parent = store
        .edit_branch(
            parent.id(),
            parent.version(),
            Edit {
                decision: Some(DecisionChange::Remove {
                    id: decision.clone(),
                    expected_version: 1,
                }),
                ..Edit::default()
            },
        )
        .unwrap();
    assert_eq!(
        projects::member(&store.conn, &project, &file)
            .unwrap()
            .unwrap()["state"],
        "reference"
    );
    assert!(!crate::boards_store::load(&store.conn, &board)
        .unwrap()
        .nodes
        .contains_key(&node));
    assert!(store
        .transfer_plan(&json!({"ids":[file]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_BOARD_UNSUPPORTED:"));
    std::fs::remove_file(d.path().join("test.png")).unwrap();
    let path = d.path().join("branches.sqtagbackup");
    store.export_backup(&path).unwrap();
    let root = d.path().join("receiver");
    let mut receiver = Store::open(&root).unwrap();
    receiver.restore_backup(&path).unwrap();
    drop(receiver);
    let receiver = Store::open(&root).unwrap();
    let reloaded_parent = receiver.load_branch(parent.id()).unwrap();
    let reloaded_child = receiver.load_branch(child.id()).unwrap();
    assert_eq!(reloaded_parent, parent);
    assert_eq!(reloaded_child, child);
    assert_eq!(
        reloaded_child.state().records.references[&reference].summary,
        "原始日照记录"
    );
    assert_eq!(
        reloaded_child.baseline().state().records.decisions[&decision].reason,
        "下午日照强"
    );
    assert_eq!(
        reloaded_child.state().records.decisions[&decision].reason,
        "保留视野"
    );
    let result = compare(&reloaded_child, &reloaded_parent).unwrap();
    assert_eq!(result.base, child.baseline().state());
    assert_eq!(result.differences.len(), 1);
}

#[test]
fn concurrent_creation_shares_one_frozen_baseline_and_stale_writes_conflict() {
    let (_d, mut first, project, board) = fixture();
    let mut second = Store::open(&first.root).unwrap();
    let start = Arc::new(std::sync::Barrier::new(2));
    let a = start.clone();
    let root = first.root.clone();
    let task = std::thread::spawn({
        let (project, board) = (project.clone(), board.clone());
        move || {
            let mut concurrent = Store::open(&root).unwrap();
            a.wait();
            create(&mut concurrent, &project, &board, &[])
        }
    });
    start.wait();
    let left = create(&mut first, &project, &board, &[]);
    let right = task.join().unwrap();
    assert_ne!(left.id(), right.id());
    assert_eq!(count(&first.conn, "branch_baselines"), 1);
    assert!(compare(&left, &right).unwrap().differences.is_empty());
    let renamed = first
        .set_branch_metadata(left.id(), 1, "更名".into(), Status::Active)
        .unwrap();
    assert!(fork(&mut second, &left)
        .unwrap_err()
        .starts_with("BRANCH_CONFLICT:"));
    assert!(second
        .edit_branch(left.id(), 1, Edit::default())
        .unwrap_err()
        .starts_with("BRANCH_CONFLICT:"));
    assert_eq!(second.load_branch(left.id()).unwrap(), renamed);
    first.boards_mutate("boards.apply", &json!({"boardId":board,"expectedVersion":1,"changes":[{"op":"rename","title":"变化后的原板"}]})).unwrap();
    let stale = second.create_branch(
        "过期".into(),
        CreateFrom::Board {
            project_id: &project,
            expected_project_version: 1,
            board_id: &board,
            expected_board_version: 1,
            materials: &BTreeSet::new(),
        },
    );
    assert!(stale.unwrap_err().starts_with("BOARD_CONFLICT:"));
    assert_eq!(count(&second.conn, "branch_baselines"), 1);
}

#[test]
fn writes_roll_back_after_snapshot_insert_and_reject_foreign_sources_and_id_reuse() {
    let (d, mut store, project, board) = fixture();
    store.conn.execute_batch("CREATE TEMP TRIGGER fail_branch BEFORE INSERT ON branches BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
    let outcome = store.create_branch(
        "失败".into(),
        CreateFrom::Board {
            project_id: &project,
            expected_project_version: 1,
            board_id: &board,
            expected_board_version: 1,
            materials: &BTreeSet::new(),
        },
    );
    assert!(outcome.unwrap_err().contains("synthetic failure"));
    assert_eq!(count(&store.conn, "branch_baselines"), 0);
    assert_eq!(count(&store.conn, "branches"), 0);
    store
        .conn
        .execute_batch("DROP TRIGGER fail_branch")
        .unwrap();
    let left = create(&mut store, &project, &board, &[]);
    let (foreign, _) = project_board(&mut store, "其他项目");
    let (file, reference) = add_picture(&mut store, d.path(), &foreign);
    assert!(store
        .edit_branch(
            left.id(),
            1,
            Edit {
                materials: Some(BTreeMap::from([(
                    file,
                    Material {
                        intent: String::new(),
                        judgment: Judgment::Adopted
                    }
                )])),
                ..Edit::default()
            }
        )
        .unwrap_err()
        .starts_with("BRANCH_SCOPE:"));
    assert!(store
        .edit_branch(
            left.id(),
            1,
            Edit {
                references: Some(&BTreeSet::from([reference])),
                ..Edit::default()
            }
        )
        .unwrap_err()
        .starts_with("BRANCH_SCOPE:"));
    let right = create(&mut store, &project, &board, &[]);
    let id = left.new_board_entity_id();
    let request = board_request(
        &left,
        json!([new_node(&id, json!({"kind":"text","text":"同一文本"}))]),
    );
    let edit = || Edit {
        board_changes: Some(&request),
        ..Edit::default()
    };
    assert!(store
        .edit_branch(right.id(), 1, edit())
        .unwrap_err()
        .starts_with("BRANCH_INVALID:"));
    store.conn.execute_batch("CREATE TEMP TRIGGER fail_edit BEFORE UPDATE ON branches BEGIN SELECT RAISE(ABORT,'synthetic edit failure'); END;").unwrap();
    assert!(store
        .edit_branch(left.id(), 1, edit())
        .unwrap_err()
        .contains("synthetic edit failure"));
    assert_eq!(store.load_branch(left.id()).unwrap(), left);
    store.conn.execute_batch("DROP TRIGGER fail_edit").unwrap();
    let updated = store.edit_branch(left.id(), 1, edit()).unwrap();
    assert!(updated.state().board.nodes.contains_key(&id));
    assert_eq!(store.load_branch(right.id()).unwrap(), right);
    let remove = board_request(
        &updated,
        json!([{"op":"removeNode","expectedVersion":1,"id":id}]),
    );
    let removed = store
        .edit_branch(
            left.id(),
            2,
            Edit {
                board_changes: Some(&remove),
                ..Edit::default()
            },
        )
        .unwrap();
    let reused = board_request(
        &removed,
        json!([new_node(&id, json!({"kind":"text","text":"尝试复用标识"}))]),
    );
    assert!(store
        .edit_branch(
            left.id(),
            3,
            Edit {
                board_changes: Some(&reused),
                ..Edit::default()
            }
        )
        .unwrap_err()
        .starts_with("BRANCH_INVALID:"));
}

#[test]
fn archive_permissions_and_project_deletion_apply_to_the_entire_lineage() {
    let (_d, mut store, project, board) = fixture();
    let parent = create(&mut store, &project, &board, &[]);
    let child = fork(&mut store, &parent).unwrap();
    let archived = store
        .set_branch_metadata(child.id(), 1, child.name.clone(), Status::Archived)
        .unwrap();
    assert!(store
        .edit_branch(child.id(), archived.version(), Edit::default())
        .unwrap_err()
        .starts_with("BRANCH_ARCHIVED:"));
    assert!(compare(&store.load_branch(child.id()).unwrap(), &parent)
        .unwrap()
        .differences
        .is_empty());
    let restored = store
        .set_branch_metadata(
            child.id(),
            archived.version(),
            child.name.clone(),
            Status::Active,
        )
        .unwrap();
    store
        .projects_mutate(
            "projects.update",
            &json!({"id":project,"expectedVersion":1,"name":"项目","goal":"","state":"archived"}),
        )
        .unwrap();
    assert!(store
        .edit_branch(child.id(), restored.version(), Edit::default())
        .unwrap_err()
        .starts_with("PROJECT_ARCHIVED:"));
    assert!(fork(&mut store, &parent)
        .unwrap_err()
        .starts_with("PROJECT_ARCHIVED:"));
    assert!(store
        .set_branch_metadata(
            child.id(),
            restored.version(),
            "新名字".into(),
            Status::Active
        )
        .unwrap_err()
        .starts_with("PROJECT_ARCHIVED:"));
    assert!(store
        .conn
        .execute("UPDATE branch_baselines SET state_json=state_json", [])
        .is_err());
    assert!(store
        .conn
        .execute("DELETE FROM boards WHERE id=?", [&board])
        .is_err());
    let (other, other_board) = project_board(&mut store, "其他项目");
    let other_branch = create(&mut store, &other, &other_board, &[]);
    store
        .conn
        .execute("DELETE FROM projects WHERE id=?", [&project])
        .unwrap();
    assert!(store
        .load_branch(child.id())
        .unwrap_err()
        .starts_with("BRANCH_NOT_FOUND:"));
    assert_eq!(count(&store.conn, "branches"), 1);
    assert_eq!(count(&store.conn, "branch_baselines"), 1);
    assert_eq!(store.load_branch(other_branch.id()).unwrap(), other_branch);
    store.validate().unwrap();
}

#[test]
fn protected_schema_19_migration_reopens_and_rolls_back_before_marking_complete() {
    let (_d, store, project, board) = fixture();
    drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 19).unwrap();
    db::validate_database(&store.conn).unwrap();
    store.conn.execute_batch("CREATE TEMP TRIGGER fail_migration BEFORE INSERT ON schema_migrations WHEN NEW.version=20 BEGIN SELECT RAISE(ABORT,'synthetic migration failure'); END;").unwrap();
    assert!(migrate_with_backup(&store.conn, &store.root)
        .unwrap_err()
        .contains("synthetic migration failure"));
    assert_eq!(current_schema(&store.conn), 19);
    assert!(store.conn.prepare("SELECT id FROM branches").is_err());
    let root = store.root.clone();
    drop(store);
    let mut store = Store::open(&root).unwrap();
    assert_eq!(current_schema(&store.conn), db::CURRENT_SCHEMA_VERSION);
    assert_eq!(count(&store.conn, "branches"), 0);
    let protected: Vec<_> = std::fs::read_dir(root.join("backups"))
        .unwrap()
        .filter_map(|path| {
            let path = path.unwrap().path();
            path.file_name()?
                .to_str()?
                .starts_with("before-branches-schema-v19-")
                .then_some(path)
        })
        .collect();
    assert_eq!(protected.len(), 2);
    for path in protected {
        let old = Connection::open(path).unwrap();
        assert_eq!(current_schema(&old), 19);
        db::validate_database(&old).unwrap();
        assert_eq!(
            crate::boards_store::load(&old, &board).unwrap().project_id,
            project
        );
    }
    create(&mut store, &project, &board, &[]);
    store.validate().unwrap();
}

#[test]
fn validation_rejects_forged_scope_downgrade_and_cyclic_creation_lineage() {
    let (_d, mut store, project, board) = fixture();
    let parent = create(&mut store, &project, &board, &[]);
    let child = fork(&mut store, &parent).unwrap();
    store.conn.pragma_update(None, "user_version", 19).unwrap();
    assert!(db::validate_database(&store.conn)
        .unwrap_err()
        .starts_with("BACKUP_INVALID:"));
    store
        .conn
        .pragma_update(None, "user_version", db::CURRENT_SCHEMA_VERSION)
        .unwrap();
    store
        .conn
        .execute(
            "UPDATE branches SET state_json=' ' || state_json WHERE id=?",
            [child.id()],
        )
        .unwrap();
    assert!(store
        .load_branch(child.id())
        .unwrap_err()
        .contains("不是规范形式"));
    store.conn.execute("UPDATE branches SET state_json=json_set(state_json,'$.board.projectId','foreign') WHERE id=?", [child.id()]).unwrap();
    assert!(db::validate_database(&store.conn)
        .unwrap_err()
        .contains("项目或研究板不一致"));
    store.conn.execute("UPDATE branches SET state_json=(SELECT state_json FROM branch_baselines WHERE id=baseline_id) WHERE id=?", [child.id()]).unwrap();
    store.validate().unwrap();
    store
        .conn
        .execute(
            "UPDATE branches SET baseline_id=? WHERE id=?",
            params![fork_identity(parent.id(), parent.version()), parent.id()],
        )
        .unwrap();
    assert!(store.load_branch(child.id()).unwrap_err().contains("循环"));
    assert!(db::validate_database(&store.conn).is_err());
}

use super::*;
use crate::fsops::{inspect, TmpDir};
use std::{fs, path::Path};

fn create(store: &mut Store, scope: Value, state: &str) -> Value {
    store
        .questions_mutate(
            "questions.create",
            &json!({
                "text":"雨棚研究", "scope":scope, "state":state
            }),
        )
        .unwrap()["question"]
        .clone()
}

fn stage(store: &mut Store, question: &Value) -> Value {
    store
        .questions_stage(&json!({
            "id":question["id"], "expectedVersion":question["version"]
        }))
        .unwrap()
}

fn edit(store: &mut Store, question: &Value, key: &str, value: Value) -> Value {
    let mut definition = question["definition"].clone();
    definition[key] = value;
    store
        .questions_mutate(
            "questions.update",
            &json!({
                "id":question["id"], "expectedVersion":question["version"],"definition":definition
            }),
        )
        .unwrap()["question"]
        .clone()
}

fn add(store: &mut Store, path: &Path, content: &str) -> String {
    fs::write(path, content).unwrap();
    let meta = inspect(path).unwrap();
    assert!(store.add_file_with_ai(&meta, false).unwrap());
    store
        .conn
        .query_row("SELECT id FROM files WHERE path=?", [&meta.path], |row| {
            row.get(0)
        })
        .unwrap()
}

fn pending(store: &Store, question: &Value) -> BTreeMap<String, i64> {
    let mut statement = store
        .conn
        .prepare("SELECT file_id,generation FROM question_candidates WHERE question_id=?")
        .unwrap();
    let rows = statement
        .query_map([question["id"].as_str().unwrap()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    rows.collect::<rusqlite::Result<BTreeMap<_, _>>>().unwrap()
}

#[test]
fn import_revision_membership_and_pause_are_scoped_and_idempotent() {
    let dir = TmpDir::new();
    let root = dir.path().join("library");
    let mut store = Store::open(&root).unwrap();
    let earlier = add(&mut store, &dir.path().join("earlier.txt"), "早期原件");
    let project = store
        .projects_mutate("projects.create", &json!({"name":"入口研究"}))
        .unwrap();
    let project_id = &project["project"]["id"];
    let local = create(&mut store, json!({"kind":"library"}), "active");
    let scoped = create(
        &mut store,
        json!({"kind":"project","projectId":project_id}),
        "paused",
    );
    let path = dir.path().join("new.txt");
    let file = add(&mut store, &path, "新资料");
    let first = stage(&mut store, &local);
    assert_eq!(first["stagedCount"], 1);
    assert!(!pending(&store, &local).contains_key(&earlier));
    assert!(!store
        .add_file_with_ai(&inspect(&path).unwrap(), false)
        .unwrap());
    let no_change = stage(&mut store, &local);
    assert_eq!(no_change["stagedCount"], 0);
    assert_eq!(no_change["generation"], first["generation"]);
    let paused = stage(&mut store, &scoped);
    assert_eq!(paused["status"], "paused");
    assert!(pending(&store, &scoped).is_empty());

    let put = |store: &mut Store, version, member| {
        store
            .projects_mutate(
                "projects.members.put",
                &json!({
                    "projectId":project_id,"fileId":file,"expectedVersion":version,
                    "expectedMemberVersion":member,"intent":"雨棚","state":"reference"
                }),
            )
            .unwrap()
    };
    put(&mut store, 1, 0);
    let active = edit(&mut store, &scoped, "state", json!("active"));
    assert!(store
        .questions_stage(&json!({"id":scoped["id"],"expectedVersion":1}))
        .unwrap_err()
        .starts_with("VERSION_CONFLICT:"));
    assert_eq!(stage(&mut store, &active)["stagedCount"], 1);
    assert_eq!(
        pending(&store, &active).keys().collect::<Vec<_>>(),
        vec![&file]
    );
    assert_eq!(stage(&mut store, &local)["stagedCount"], 0);
    let initial_revision = pending(&store, &active)[&file];
    put(&mut store, 2, 1);
    assert_eq!(stage(&mut store, &active)["stagedCount"], 0);

    let active = edit(&mut store, &active, "state", json!("paused"));
    fs::write(&path, "更新后的文件内容较长").unwrap();
    assert!(store.refresh_metadata(&file).unwrap());
    assert_eq!(stage(&mut store, &active)["status"], "paused");
    assert_eq!(pending(&store, &active)[&file], initial_revision);
    drop(store);
    let mut store = Store::open(&root).unwrap();
    let active = edit(&mut store, &active, "state", json!("active"));
    assert_eq!(stage(&mut store, &active)["stagedCount"], 1);
    assert!(pending(&store, &active)[&file] > initial_revision);
    let update_revision = pending(&store, &active)[&file];
    store
        .projects_mutate(
            "projects.members.remove",
            &json!({
                "projectId":project_id,"fileId":file,"expectedVersion":3,"expectedMemberVersion":2
            }),
        )
        .unwrap();
    assert_eq!(stage(&mut store, &active)["stagedCount"], 1);
    assert!(pending(&store, &active)[&file] > update_revision);
    assert_eq!(pending(&store, &active).len(), 1);
    let rewritten = edit(&mut store, &active, "text", json!("另一问题"));
    assert!(pending(&store, &rewritten).is_empty());
    assert_eq!(stage(&mut store, &rewritten)["stagedCount"], 0);
}

#[test]
fn batches_are_bounded_and_candidate_failure_does_not_advance_cursor() {
    let dir = TmpDir::new();
    let mut store = Store::open(&dir.path().join("library")).unwrap();
    let question = create(&mut store, json!({"kind":"library"}), "active");
    for index in 0..103 {
        add(&mut store, &dir.path().join(format!("{index}.txt")), "资料");
    }
    let watermark: i64 = store
        .conn
        .query_row("SELECT max(generation) FROM question_changes", [], |r| {
            r.get(0)
        })
        .unwrap();
    store
        .conn
        .execute_batch("BEGIN;UPDATE files SET status='missing';ROLLBACK;")
        .unwrap();
    assert_eq!(
        store
            .conn
            .query_row("SELECT max(generation) FROM question_changes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        watermark
    );
    store.conn.execute_batch("CREATE TEMP TRIGGER fail_stage BEFORE INSERT ON question_candidates BEGIN SELECT RAISE(ABORT,'candidate write test'); END;").unwrap();
    assert!(store
        .questions_stage(&json!({"id":question["id"],"expectedVersion":1}))
        .is_err());
    assert!(pending(&store, &question).is_empty());
    assert_eq!(
        store
            .conn
            .query_row("SELECT generation FROM question_progress", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    store
        .conn
        .execute_batch("DROP TRIGGER fail_stage;")
        .unwrap();
    let batch = stage(&mut store, &question);
    assert_eq!(batch["stagedCount"], 100);
    assert_eq!(batch["hasMore"], true);
    let tail = stage(&mut store, &question);
    assert_eq!(tail["stagedCount"], 3);
    assert_eq!(tail["hasMore"], false);
    assert_eq!(tail["generation"], watermark);
    assert_eq!(pending(&store, &question).len(), 103);
    assert_eq!(stage(&mut store, &question)["stagedCount"], 0);
}

#[test]
fn v13_upgrade_and_current_backup_preserve_the_correct_progress() {
    let dir = TmpDir::new();
    let root = dir.path().join("library");
    let mut store = Store::open(&root).unwrap();
    let question = create(&mut store, json!({"kind":"library"}), "active");
    drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 13).unwrap();
    let older = dir.path().join("v13.sqtagbackup");
    store.export_backup(&older).unwrap();
    drop(store);
    let mut store = Store::open(&root).unwrap();
    assert!(pending(&store, &question).is_empty());
    assert_eq!(stage(&mut store, &question)["generation"], 0);
    let file = add(&mut store, &dir.path().join("new.txt"), "新资料");
    assert_eq!(stage(&mut store, &question)["stagedCount"], 1);
    let staged = pending(&store, &question);
    let backup = dir.path().join("current.sqtagbackup");
    store.export_backup(&backup).unwrap();
    store.restore_backup(&older).unwrap();
    assert_eq!(stage(&mut store, &question)["generation"], 0);
    store.restore_backup(&backup).unwrap();
    assert_eq!(pending(&store, &question), staged);
    assert_eq!(stage(&mut store, &question)["stagedCount"], 0);
    store
        .conn
        .execute("UPDATE files SET status='missing' WHERE id=?", [&file])
        .unwrap();
    assert_eq!(stage(&mut store, &question)["stagedCount"], 1);
    assert!(pending(&store, &question)[&file] > staged[&file]);
    store.validate().unwrap();

    store
        .conn
        .execute_batch(
            "CREATE TRIGGER unexpected_file_trigger AFTER UPDATE ON files BEGIN SELECT 1; END",
        )
        .unwrap();
    let unsafe_backup = dir.path().join("extra-trigger.sqtagbackup");
    store.export_backup(&unsafe_backup).unwrap();
    assert!(crate::backup::inspect_backup(&unsafe_backup, &root)
        .err()
        .unwrap()
        .starts_with("BACKUP_INVALID:"));
}

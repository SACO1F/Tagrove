use super::*;
use crate::fsops::{inspect, TmpDir};
use std::{fs, path::Path};

fn create(store: &mut Store, scope: Value) -> Value {
    store
        .questions_mutate(
            "questions.create",
            &json!({
                "text":"雨棚","scope":scope,"state":"active"
            }),
        )
        .unwrap()["question"]
        .clone()
}

fn request(q: &Value) -> Value {
    json!({"id":q["id"],"expectedVersion":q["version"]})
}

fn run(store: &mut Store, q: &Value) -> Value {
    store.questions_stage(&request(q)).unwrap();
    let plan = store.question_match_plan(&request(q)).unwrap().unwrap();
    store.question_match_commit(plan.evaluate()).unwrap()
}

fn add(store: &mut Store, path: &Path, body: &str) -> String {
    fs::write(path, body).unwrap();
    let file = inspect(path).unwrap();
    assert!(store.add_file_with_ai(&file, false).unwrap());
    store
        .conn
        .query_row("SELECT id FROM files WHERE path=?", [&file.path], |r| {
            r.get(0)
        })
        .unwrap()
}

fn index(store: &Store) {
    for _ in 0..20 {
        let Some(work) = store.search_next().unwrap() else {
            return;
        };
        store
            .search_commit(&work, crate::search::read(&work))
            .unwrap();
    }
    panic!("index did not drain");
}

fn findings(store: &Store, q: &Value) -> Vec<Value> {
    store.question_findings(&json!({"id":q["id"]})).unwrap()["findings"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn feedback_survives_upgrade_reopen_and_restore_and_is_bound_to_question_and_content() {
    let dir = TmpDir::new();
    let root = dir.path().join("library");
    let mut store = Store::open(&root).unwrap();
    let scope = json!({"kind":"library"});
    let q = create(&mut store, scope.clone());
    let other = create(&mut store, scope.clone());
    let path = dir.path().join("雨棚.txt");
    let id = add(&mut store, &path, "原来的内容");
    assert_eq!(run(&mut store, &q)["newCount"], 1);
    assert_eq!(run(&mut store, &other)["newCount"], 1);
    let digest = findings(&store, &q)[0]["digest"].clone();

    crate::question_feedback::drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 16).unwrap();
    store.validate().unwrap();
    drop(store);
    let mut store = Store::open(&root).unwrap();
    assert_eq!(findings(&store, &q)[0]["feedback"], "unreviewed");
    let review = |expected: &str, next: &str| {
        json!({"id":q["id"],"expectedVersion":q["version"],"digest":digest,
            "expectedFeedback":expected,"feedback":next})
    };
    let rejected = review("unreviewed", "rejected");
    assert_eq!(
        store.question_review(&rejected).unwrap()["feedback"],
        "rejected"
    );
    assert_eq!(
        store.question_review(&rejected).unwrap()["feedback"],
        "rejected"
    );
    assert!(store
        .question_review(&review("unreviewed", "accepted"))
        .unwrap_err()
        .starts_with("QUESTION_FEEDBACK_CONFLICT:"));
    assert_eq!(findings(&store, &other)[0]["feedback"], "unreviewed");
    assert_eq!(
        store.question_summaries(&json!({"id":q["id"]})).unwrap()["summaries"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    add(&mut store, &dir.path().join("雨棚-副本.txt"), "原来的内容");
    assert_eq!(run(&mut store, &q)["newCount"], 0);
    let row = &findings(&store, &q)[0];
    assert_eq!(row["feedback"], "rejected");
    assert_eq!(row["currentSourceCount"], 2);
    fs::write(&path, "已经改动的资料").unwrap();
    store.refresh_metadata(&id).unwrap();
    assert_eq!(run(&mut store, &q)["newCount"], 1);
    let rows = findings(&store, &q);
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows.iter().find(|r| r["digest"] != digest).unwrap()["feedback"],
        "unreviewed"
    );

    assert_eq!(
        store
            .question_review(&review("rejected", "accepted"))
            .unwrap()["feedback"],
        "accepted"
    );
    drop(store);
    let store = Store::open(&root).unwrap();
    assert_eq!(
        findings(&store, &q)
            .iter()
            .find(|r| r["digest"] == digest)
            .unwrap()["feedback"],
        "accepted"
    );
    let backup = dir.path().join("feedback.sqtagbackup");
    store.export_backup(&backup).unwrap();
    let mut receiver = Store::open(&dir.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(findings(&receiver, &q), findings(&store, &q));
    receiver
        .question_review(&review("accepted", "unreviewed"))
        .unwrap();
    assert!(findings(&receiver, &q)
        .iter()
        .all(|r| r["feedback"] == "unreviewed"));
    receiver.question_review(&rejected).unwrap();
    receiver
        .questions_mutate(
            "questions.update",
            &json!({
                "id":q["id"],"expectedVersion":q["version"],
                "definition":{"text":"立面","scope":scope,"state":"active"}
            }),
        )
        .unwrap();
    assert!(findings(&receiver, &q).is_empty());
    assert!(receiver
        .question_review(&rejected)
        .unwrap_err()
        .starts_with("QUESTION_FEEDBACK_CONFLICT:"));
    receiver.validate().unwrap();
}

#[test]
fn waits_for_current_body_deduplicates_copies_and_marks_old_content() {
    let dir = TmpDir::new();
    let mut store = Store::open(&dir.path().join("library")).unwrap();
    store.search_control("enable").unwrap();
    let q = create(&mut store, json!({"kind":"library"}));
    let a = dir.path().join("a.txt");
    let b = dir.path().join("b.txt");
    let aid = add(&mut store, &a, "同一份雨棚资料");
    let bid = add(&mut store, &b, "同一份雨棚资料");
    let waiting = run(&mut store, &q);
    assert_eq!(waiting["processedCount"], 0);
    assert_eq!(waiting["remainingCount"], 2);
    index(&store);
    assert_eq!(run(&mut store, &q)["newCount"], 1);
    let original = findings(&store, &q).remove(0);
    assert_eq!(original["currentSourceCount"], 2);
    let source_request = |finding: &Value| {
        json!({
            "id":q["id"],"digest":finding["digest"],"fileId":finding["source"]["fileId"],
            "revision":finding["source"]["revision"]
        })
    };
    assert_eq!(
        store
            .question_finding_source(&source_request(&original))
            .unwrap()["fileId"],
        original["source"]["fileId"]
    );
    assert_eq!(run(&mut store, &q)["processedCount"], 0);

    fs::write(&a, "墙面与照明").unwrap();
    store.refresh_metadata(&aid).unwrap();
    index(&store);
    assert_eq!(run(&mut store, &q)["invalidatedCount"], 0);
    let still_current = findings(&store, &q).remove(0);
    assert_eq!(still_current["source"]["fileId"], bid);
    assert_eq!(still_current["currentSourceCount"], 1);

    fs::write(&b, "修改后的雨棚依据").unwrap();
    assert!(store
        .question_finding_source(&source_request(&still_current))
        .unwrap_err()
        .starts_with("QUESTION_SOURCE_STALE:"));
    store.refresh_metadata(&bid).unwrap();
    index(&store);
    let updated = run(&mut store, &q);
    assert_eq!(updated["newCount"], 1);
    assert_eq!(updated["invalidatedCount"], 1);
    let rows = findings(&store, &q);
    let stale = rows
        .iter()
        .find(|r| r["digest"] == original["digest"])
        .unwrap();
    assert_eq!(stale["status"], "invalidated");
    assert_eq!(
        stale["source"]["revision"],
        still_current["source"]["revision"]
    );
    assert!(rows.iter().any(|r| r["status"] == "current"));

    let backup = dir.path().join("findings.sqtagbackup");
    store.export_backup(&backup).unwrap();
    let mut receiver = Store::open(&dir.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(findings(&receiver, &q), rows);
    assert_eq!(run(&mut receiver, &q)["newCount"], 0);
}

#[test]
fn project_exit_invalidates_and_newer_changes_and_pause_fence_inflight_work() {
    let dir = TmpDir::new();
    let mut store = Store::open(&dir.path().join("library")).unwrap();
    let p = store
        .projects_mutate("projects.create", &json!({"name":"空间"}))
        .unwrap()["project"]["id"]
        .clone();
    let q = create(&mut store, json!({"kind":"project","projectId":p}));
    let path = dir.path().join("雨棚.txt");
    let id = add(&mut store, &path, "原件");
    let _outside = add(&mut store, &dir.path().join("雨棚-其他.txt"), "板外");
    store.projects_mutate("projects.members.put",&json!({
        "projectId":p,"fileId":id,"expectedVersion":1,"expectedMemberVersion":0,"intent":"","state":"reference"
    })).unwrap();
    store.questions_stage(&request(&q)).unwrap();
    let in_flight = store
        .question_match_plan(&request(&q))
        .unwrap()
        .unwrap()
        .evaluate();
    fs::write(&path, "原件变化").unwrap();
    store.refresh_metadata(&id).unwrap();
    let rejected = store.question_match_commit(in_flight).unwrap();
    assert_eq!(rejected["processedCount"], 0);
    assert_eq!(rejected["remainingCount"], 1);
    assert_eq!(run(&mut store, &q)["newCount"], 1);
    assert_eq!(findings(&store, &q).len(), 1);

    store
        .projects_mutate(
            "projects.members.remove",
            &json!({
                "projectId":p,"fileId":id,"expectedVersion":2,"expectedMemberVersion":1
            }),
        )
        .unwrap();
    store.questions_stage(&request(&q)).unwrap();
    let in_flight = store
        .question_match_plan(&request(&q))
        .unwrap()
        .unwrap()
        .evaluate();
    let mut definition = q["definition"].clone();
    definition["state"] = json!("paused");
    let paused = store
        .questions_mutate(
            "questions.update",
            &json!({
                "id":q["id"],"expectedVersion":q["version"],"definition":definition
            }),
        )
        .unwrap()["question"]
        .clone();
    assert!(store
        .question_match_commit(in_flight)
        .unwrap_err()
        .starts_with("VERSION_CONFLICT:"));
    assert!(store
        .question_match_plan(&request(&paused))
        .unwrap()
        .is_none());
    definition["state"] = json!("active");
    let active = store
        .questions_mutate(
            "questions.update",
            &json!({
                "id":paused["id"],"expectedVersion":paused["version"],"definition":definition
            }),
        )
        .unwrap()["question"]
        .clone();
    assert_eq!(run(&mut store, &active)["invalidatedCount"], 1);
    assert_eq!(findings(&store, &active)[0]["status"], "invalidated");
}

#[test]
fn upgrades_a_v14_library_with_pending_candidates() {
    let dir = TmpDir::new();
    let root = dir.path().join("library");
    let mut store = Store::open(&root).unwrap();
    let q = create(&mut store, json!({"kind":"library"}));
    add(&mut store, &dir.path().join("雨棚.txt"), "资料");
    assert_eq!(
        store.questions_stage(&request(&q)).unwrap()["stagedCount"],
        1
    );
    drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 14).unwrap();
    store.validate().unwrap();
    drop(store);
    let mut upgraded = Store::open(&root).unwrap();
    assert_eq!(run(&mut upgraded, &q)["newCount"], 1);
    assert_eq!(findings(&upgraded, &q).len(), 1);
}

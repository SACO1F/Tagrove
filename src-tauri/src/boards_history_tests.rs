use crate::{boards_history, db::Store, model::*};
use rusqlite::Connection;
use serde_json::{json, Value};
fn fixture() -> (crate::fsops::TmpDir, Store, Value) {
    let d = crate::fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"历史"}))
        .unwrap()["project"]
        .clone();
    let b = s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":p["id"],"title":"原始标题"}),
        )
        .unwrap();
    (d, s, b)
}
fn apply(s: &mut Store, b: &Value, changes: Value) -> Value {
    s.boards_mutate("boards.apply",&json!({"boardId":b["board"]["id"],"expectedVersion":b["board"]["version"],"changes":changes})).unwrap()
}
fn rename(s: &mut Store, b: &Value, title: &str) -> Value {
    apply(s, b, json!([{"op":"rename","title":title}]))
}
fn undo(s: &mut Store, b: &Value) -> Result<Value> {
    s.board_operation_undo(&json!({"boardId":b["board"]["id"],"id":b["operationId"],"expectedVersion":b["board"]["version"]}))
}
fn get(s: &Store, b: &Value) -> Value {
    s.boards_read("boards.get", &json!({"boardId":b["board"]["id"]}))
        .unwrap()
}
fn list(s: &Store, b: &Value) -> Value {
    s.board_operations_read(
        "boards.operations.list",
        &json!({"boardId":b["board"]["id"]}),
    )
    .unwrap()
}
fn node(id: &str) -> Value {
    json!({"op":"putNode","expectedVersion":0,"node":{"id":id,"version":1,"x":0,"y":0,"width":240,"height":160,"parentId":null,"content":{"kind":"text","text":"备注"}}})
}
#[test]
fn undo_survives_store_reopen_and_backup_restore_with_durable_compensation() {
    let (d, mut s, b) = fixture();
    let edited = rename(&mut s, &b, "修改后");
    let backup = d.path().join("history.sqtagbackup");
    s.export_backup(&backup).unwrap();
    drop(s);
    let mut s = Store::open(&d.path().join("library")).unwrap();
    assert_eq!(list(&s, &b)["operations"][0]["canUndo"], true);
    let restored = undo(&mut s, &edited).unwrap();
    assert_eq!(restored["board"]["title"], "原始标题");
    assert_eq!(restored["board"]["version"], 3);
    assert!(undo(&mut s, &edited).is_err());
    s.validate().unwrap();
    let mut other = Store::open(&d.path().join("receiver")).unwrap();
    other.restore_backup(&backup).unwrap();
    assert!(undo(&mut other, &edited).is_ok());
    other.validate().unwrap();
    drop(other);
    let mut other = Store::open(&d.path().join("receiver")).unwrap();
    assert!(undo(&mut other, &edited).is_err());
}
#[test]
fn undo_graph_delete_restores_cards_edges_and_monotonic_versions() {
    let (_d, mut s, b) = fixture();
    let graph = apply(
        &mut s,
        &b,
        json!([node("a"),node("b"),{"op":"putEdge","expectedVersion":0,"edge":{"id":"e","version":1,"source":"a","target":"b","relation":"related","label":"关联"}}]),
    );
    let deleted = apply(
        &mut s,
        &graph,
        json!([{"op":"removeNode","id":"a","expectedVersion":1},{"op":"removeEdge","id":"e","expectedVersion":1}]),
    );
    let restored = undo(&mut s, &deleted).unwrap();
    assert_eq!(restored["board"]["nodes"]["a"]["version"], 2);
    assert_eq!(restored["board"]["nodes"]["b"]["version"], 1);
    assert_eq!(restored["board"]["edges"]["e"]["version"], 2);
    assert_eq!(restored["board"]["version"], 4);
    s.validate().unwrap();
    let mut moved = restored["board"]["nodes"]["a"].clone();
    moved["version"] = json!(3);
    moved["x"] = json!(80);
    let moved = apply(
        &mut s,
        &restored,
        json!([{"op":"putNode","expectedVersion":2,"node":moved}]),
    );
    let reverted = undo(&mut s, &moved).unwrap();
    assert_eq!(reverted["board"]["nodes"]["a"]["x"], 0.0);
    assert_eq!(reverted["board"]["nodes"]["a"]["version"], 4);
    s.validate().unwrap();
}
#[test]
fn later_edits_creation_compensation_and_cross_board_requests_are_rejected() {
    let (_d, mut s, b) = fixture();
    assert!(undo(&mut s, &b).is_err());
    let first = rename(&mut s, &b, "一");
    let second = rename(&mut s, &first, "二");
    assert!(undo(&mut s, &first).is_err());
    let reversed = undo(&mut s, &second).unwrap();
    assert!(undo(&mut s, &reversed).is_err());
    assert!(undo(&mut s, &first).is_err());
    let project = b["board"]["projectId"].clone();
    let other = s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":project,"title":"另板"}),
        )
        .unwrap();
    let mut wrong = first.clone();
    wrong["board"]["id"] = other["board"]["id"].clone();
    assert!(undo(&mut s, &wrong).unwrap_err().starts_with("BOARD_SCOPE"));
    let mut q = json!({"boardId":b["board"]["id"],"id":first["operationId"],"expectedVersion":first["board"]["version"]});
    q["sql"] = json!("ignored?");
    assert!(s.board_operation_undo(&q).is_err());
    let detail = s
        .board_operations_read(
            "boards.operations.get",
            &json!({"boardId":b["board"]["id"],"id":second["operationId"]}),
        )
        .unwrap();
    assert_eq!(detail["operation"]["before"]["title"], "一");
    assert_eq!(detail["operation"]["after"]["title"], "二");
    assert_eq!(detail["operation"]["canUndo"], false);
}
#[test]
fn independent_connections_cannot_undo_over_a_newer_commit() {
    let (d, mut s, b) = fixture();
    let edited = rename(&mut s, &b, "一");
    let mut other = Store::open(&d.path().join("library")).unwrap();
    let latest = rename(&mut other, &edited, "二");
    assert!(undo(&mut s, &edited).is_err());
    assert_eq!(get(&s, &b)["board"], latest["board"]);
    assert!(undo(&mut s, &latest).is_ok());
    assert_eq!(get(&other, &b)["board"]["title"], "一");
}
#[test]
fn history_insert_failure_rolls_back_edit_creation_and_undo() {
    let (_d, mut s, b) = fixture();
    let edited = rename(&mut s, &b, "一");
    let history = list(&s, &b);
    s.conn.execute_batch("CREATE TEMP TRIGGER fail_history BEFORE INSERT ON board_operations BEGIN SELECT RAISE(ABORT,'journal unavailable');END;").unwrap();
    assert!(s.boards_mutate("boards.apply",&json!({"boardId":edited["board"]["id"],"expectedVersion":2,"changes":[{"op":"rename","title":"不可提交"}]})).is_err());
    assert!(undo(&mut s, &edited).is_err());
    assert!(s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":b["board"]["projectId"],"title":"不可创建"})
        )
        .is_err());
    assert_eq!(get(&s, &b)["board"], edited["board"]);
    assert_eq!(list(&s, &b), history);
    assert_eq!(
        s.conn
            .query_row("SELECT count(*) FROM boards", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn v11_migration_preserves_legacy_boards_without_fabricated_history_and_rolls_back() {
    let (d, mut s, b) = fixture();
    let legacy = rename(&mut s, &b, "旧版内容");
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;PRAGMA user_version=11;").unwrap();
    let backup = d.path().join("v11.sqtagbackup");
    s.export_backup(&backup).unwrap();
    drop(s);
    let mut s = Store::open(&d.path().join("library")).unwrap();
    assert_eq!(get(&s, &b)["board"], legacy["board"]);
    assert_eq!(list(&s, &b)["total"], 0);
    let edited = rename(&mut s, &legacy, "新操作");
    assert!(undo(&mut s, &edited).is_ok());
    s.validate().unwrap();
    let copies: Vec<_> = std::fs::read_dir(s.root.join("backups"))
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("before-board-history-schema-v11-")
        })
        .collect();
    assert!(copies.iter().any(|e| {
        let c = Connection::open(e.path()).unwrap();
        c.query_row("SELECT count(*) FROM boards WHERE version=2", [], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap()
            == 1
    }));
    s.restore_backup(&backup).unwrap();
    assert_eq!(list(&s, &b)["total"], 0);
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;PRAGMA user_version=11;CREATE TEMP TRIGGER fail_history_migration BEFORE INSERT ON schema_migrations WHEN NEW.version=12 BEGIN SELECT RAISE(ABORT,'migration failure');END;").unwrap();
    assert!(boards_history::migrate(&s.conn).is_err());
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        11
    );
    assert_eq!(
        s.conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='board_operations'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
#[test]
fn tampered_snapshots_and_downgraded_history_headers_are_rejected() {
    let (d, mut s, b) = fixture();
    let edited = rename(&mut s, &b, "一");
    s.conn.pragma_update(None, "user_version", 11).unwrap();
    assert!(s.validate().is_err());
    s.conn.pragma_update(None, "user_version", crate::db::CURRENT_SCHEMA_VERSION).unwrap();
    let mut forged = b["board"].clone();
    forged["title"] = json!("伪造但格式正确的前状态");
    s.conn
        .execute(
            "UPDATE board_operations SET before_json=? WHERE id=?",
            rusqlite::params![forged.to_string(), edited["operationId"].as_str().unwrap()],
        )
        .unwrap();
    assert!(s.validate().is_err());
    assert!(undo(&mut s, &edited).is_err());
    assert!(s
        .export_backup(&d.path().join("invalid.sqtagbackup"))
        .is_err());
}

#[test]
fn undo_restores_original_reference_identity_even_after_reference_is_deleted() {
    let (d, mut s, b) = fixture();
    let path = d.path().join("source.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([20, 50, 80]))
        .save(&path)
        .unwrap();
    s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let file: String = s
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    s.projects_mutate("projects.members.put",&json!({"projectId":b["board"]["projectId"],"fileId":file,"expectedVersion":1,"expectedMemberVersion":0,"intent":"区域","state":"reference"})).unwrap();
    let source = s
        .evidence_read("evidence.document", &json!({"fileId":file}))
        .unwrap()["source"]
        .clone();
    let r=s.evidence_mutate("evidence.create",&json!({"projectId":b["board"]["projectId"],"body":{"kind":"image","source":source,"rect":{"x":0,"y":0,"width":0.5,"height":1}},"note":"原区域"})).unwrap()["ref"].clone();
    let mut card = node("r");
    card["node"]["content"] = json!({"kind":"reference","referenceId":r["id"]});
    let added = apply(&mut s, &b, json!([card]));
    let removed = apply(
        &mut s,
        &added,
        json!([{"op":"removeNode","id":"r","expectedVersion":1}]),
    );
    s.conn
        .execute(
            "UPDATE evidence_refs SET state='deleted' WHERE id=?",
            [r["id"].as_str().unwrap()],
        )
        .unwrap();
    let restored = undo(&mut s, &removed).unwrap();
    assert_eq!(
        restored["board"]["nodes"]["r"]["content"]["referenceId"],
        r["id"]
    );
    assert_eq!(restored["board"]["nodes"]["r"]["version"], 2);
    s.validate().unwrap();
}
#[test]
fn bounded_history_rejects_growth_without_partial_save_or_silent_pruning() {
    let (_d, mut s, b) = fixture();
    let nodes: Vec<Value> = (0..30)
        .map(|i| {
            let mut n = node(&format!("n{i}"));
            n["node"]["content"]["text"] = json!("a".repeat(16 * 1024));
            n
        })
        .collect();
    let mut current = apply(&mut s, &b, json!(nodes));
    let mut limited = false;
    for i in 0..50 {
        let result=s.boards_mutate("boards.apply",&json!({"boardId":b["board"]["id"],"expectedVersion":current["board"]["version"],"changes":[{"op":"rename","title":format!("修改{i}")}]}));
        match result {
            Ok(next) => current = next,
            Err(e) => {
                assert!(e.starts_with("BOARD_HISTORY_LIMIT"));
                limited = true;
                break;
            }
        }
    }
    assert!(limited);
    assert_eq!(get(&s, &b)["board"], current["board"]);
    assert!(list(&s, &b)["total"].as_u64().unwrap() > 2);
    s.validate().unwrap();
}

#[test]
fn forged_compensation_cannot_change_both_head_and_history_to_a_different_result() {
    let (d, mut s, b) = fixture();
    let edited = rename(&mut s, &b, "编辑后");
    let undone = undo(&mut s, &edited).unwrap();
    let mut forged = undone["board"].clone();
    forged["title"] = json!("伪造补偿结果");
    s.conn
        .execute(
            "UPDATE boards SET title=? WHERE id=?",
            rusqlite::params!["伪造补偿结果", b["board"]["id"].as_str().unwrap()],
        )
        .unwrap();
    s.conn
        .execute(
            "UPDATE board_operations SET after_json=? WHERE id=?",
            rusqlite::params![forged.to_string(), undone["operationId"].as_str().unwrap()],
        )
        .unwrap();
    assert!(s.validate().is_err());
    assert!(s
        .export_backup(&d.path().join("forged-compensation.sqtagbackup"))
        .is_err());
}

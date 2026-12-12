use super::*;
use crate::anchors::Range;
#[test]
fn real_image_region_is_saved_and_backup_keeps_coordinates() {
    let (d, mut s, _, p, _) = fixture();
    let path = d.path().join("region.png");
    image::RgbImage::from_pixel(32, 24, image::Rgb([80, 120, 180]))
        .save(&path)
        .unwrap();
    s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let fid: String = s
        .conn
        .query_row("SELECT id FROM files WHERE name='region.png'", [], |r| {
            r.get(0)
        })
        .unwrap();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":2,"expectedMemberVersion":0,"intent":"局部","state":"reference"})).unwrap();
    let f = s.file_metadata(&fid).unwrap();
    let body = Body::Image {
        source: ImageSource {
            file_id: fid,
            revision: f.revision,
            identity: f.identity,
        },
        rect: Rect {
            x: 0.1,
            y: 0.2,
            width: 0.3,
            height: 0.4,
        },
    };
    let saved = create(&mut s, &p, &body);
    let path = s.root.join("region.sqtagbackup");
    s.export_backup(&path).unwrap();
    s.restore_backup(&path).unwrap();
    assert_eq!(
        snapshot(&s.conn, saved["ref"]["id"].as_str().unwrap()).unwrap()["body"]["rect"],
        json!({"x":0.1,"y":0.2,"width":0.3,"height":0.4})
    );
}
#[test]
fn project_undo_survives_restart_and_does_not_touch_other_project() {
    let (d, mut s, fid, p, _) = fixture();
    let other = s
        .projects_mutate("projects.create", &json!({"name":"另一个项目"}))
        .unwrap()["project"]
        .clone();
    let pid = p["id"].as_str().unwrap();
    let oid: String = s
        .conn
        .query_row(
            "SELECT id FROM operation_log WHERE project_id=? AND entity_version=2",
            [pid],
            |r| r.get(0),
        )
        .unwrap();
    drop(s);
    let mut s = Store::open(&d.path().join("library")).unwrap();
    s.operation_undo(&json!({"id":oid,"expectedVersion":2}))
        .unwrap();
    assert!(crate::projects::member(&s.conn, pid, &fid)
        .unwrap()
        .is_none());
    assert_eq!(
        crate::projects::project(&s.conn, other["id"].as_str().unwrap()).unwrap(),
        other
    );
}
#[test]
fn later_project_write_blocks_undo_and_removed_relation_can_be_restored() {
    let (_d, mut s, fid, p, _) = fixture();
    let pid = p["id"].as_str().unwrap();
    let old: String = s
        .conn
        .query_row(
            "SELECT id FROM operation_log WHERE project_id=? AND entity_version=2",
            [pid],
            |r| r.get(0),
        )
        .unwrap();
    s.projects_mutate(
        "projects.members.remove",
        &json!({"projectId":pid,"fileId":fid,"expectedVersion":2,"expectedMemberVersion":1}),
    )
    .unwrap();
    assert!(s
        .operation_undo(&json!({"id":old,"expectedVersion":2}))
        .unwrap_err()
        .starts_with("VERSION_CONFLICT"));
    let remove: String = s
        .conn
        .query_row(
            "SELECT id FROM operation_log WHERE project_id=? AND entity_version=3",
            [pid],
            |r| r.get(0),
        )
        .unwrap();
    s.operation_undo(&json!({"id":remove,"expectedVersion":3}))
        .unwrap();
    let m = crate::projects::member(&s.conn, pid, &fid)
        .unwrap()
        .unwrap();
    assert_eq!(m["intent"], "只参考文本");
    assert_eq!(m["version"], 2);
}
#[test]
fn v9_migration_preserves_project_and_creates_verified_protection_copy() {
    let (d, s, _, p, _) = fixture();
    let pid = p["id"].as_str().unwrap();
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;DROP TABLE board_edges;DROP TABLE board_nodes;DROP TABLE boards;DELETE FROM schema_migrations WHERE version=11;DROP TABLE operation_compensations;DROP TABLE evidence_operations;DROP TABLE evidence_refs;DELETE FROM schema_migrations WHERE version=10;PRAGMA user_version=9;").unwrap();
    drop(s);
    let s = Store::open(&d.path().join("library")).unwrap();
    assert_eq!(
        crate::projects::project(&s.conn, pid).unwrap()["version"],
        2
    );
    let b = Connection::open(s.root.join("backups/before-evidence-schema-v9.sqlite")).unwrap();
    assert_eq!(
        b.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        9
    );
    crate::db::validate_database(&b).unwrap();
}
#[test]
fn migration_failure_rolls_back_and_downgraded_header_is_rejected() {
    let (_d, s, _, _, _) = fixture();
    s.conn.pragma_update(None, "user_version", 9).unwrap();
    assert!(crate::db::validate_database(&s.conn)
        .unwrap_err()
        .starts_with("BACKUP_INVALID"));
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;DROP TABLE board_edges;DROP TABLE board_nodes;DROP TABLE boards;DELETE FROM schema_migrations WHERE version=11;DROP TABLE operation_compensations;DROP TABLE evidence_operations;DROP TABLE evidence_refs;DELETE FROM schema_migrations WHERE version=10;CREATE TRIGGER fail_schema BEFORE INSERT ON schema_migrations WHEN NEW.version=10 BEGIN SELECT RAISE(ABORT,'forced');END;").unwrap();
    assert!(migrate(&s.conn).is_err());
    assert_eq!(
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='evidence_refs'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        9
    );
}
#[test]
fn project_creation_compensation_archives_instead_of_cascading_data() {
    let (_d, mut s, _, _, _) = fixture();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"可撤回创建"}))
        .unwrap()["project"]
        .clone();
    let oid: String = s
        .conn
        .query_row(
            "SELECT id FROM operation_log WHERE project_id=?",
            [p["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    s.operation_undo(&json!({"id":oid,"expectedVersion":1}))
        .unwrap();
    assert_eq!(
        crate::projects::project(&s.conn, p["id"].as_str().unwrap()).unwrap()["state"],
        "archived"
    );
    assert!(s
        .operation_undo(&json!({"id":oid,"expectedVersion":1}))
        .is_err());
}
fn fixture() -> (crate::fsops::TmpDir, Store, String, Value, Body) {
    let d = crate::fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    s.search_control("enable").unwrap();
    let path = d.path().join("quote.txt");
    std::fs::write(&path, "前😀精确摘录\n独立证据").unwrap();
    s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
        .unwrap();
    while let Some(w) = s.search_next().unwrap() {
        s.search_commit(&w, crate::search::read(&w)).unwrap();
    }
    let fid: String = s
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"引用项目"}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":1,"expectedMemberVersion":0,"intent":"只参考文本","state":"reference"})).unwrap();
    let f = s.file_metadata(&fid).unwrap();
    let anchor = s
        .anchor_document(&f)
        .unwrap()
        .anchor(Range { start: 1, end: 6 }, None)
        .unwrap();
    (d, s, fid, p, Body::Text { anchor })
}
fn create(s: &mut Store, p: &Value, body: &Body) -> Value {
    s.evidence_mutate(
        "evidence.create",
        &json!({"projectId":p["id"],"body":body,"note":"用户意图"}),
    )
    .unwrap()
}
#[test]
fn board_export_snapshot_keeps_saved_text_when_index_is_disabled() {
    let (dir, mut store, _, project, body) = fixture();
    let reference = create(&mut store, &project, &body);
    let reference_id = reference["ref"]["id"].as_str().unwrap();
    let board = store
        .boards_mutate(
            "boards.create",
            &json!({
                "projectId":project["id"],"title":"摘录"
            }),
        )
        .unwrap();
    let saved = store
        .boards_mutate(
            "boards.apply",
            &json!({
                "boardId":board["board"]["id"],"expectedVersion":1,
                "changes":[{"op":"putNode","expectedVersion":0,"node":{
                    "id":"quote","version":1,"x":0,"y":0,"width":240,"height":160,"parentId":null,
                    "content":{"kind":"reference","referenceId":reference_id}
                }}]
            }),
        )
        .unwrap();
    let preview = |store: &Store| {
        store
            .boards_read(
                "boards.exportPreview",
                &json!({
                    "boardId":saved["board"]["id"],"expectedVersion":saved["board"]["version"]
                }),
            )
            .unwrap()["manifest"]["sources"][reference_id]
            .clone()
    };
    let current = preview(&store);
    assert_eq!(current["availability"], "current");
    assert_eq!(
        current["excerpt"],
        json!({
            "kind":"text","quote":"😀精确摘录","target":{"kind":"text"},"range":{"start":1,"end":6}
        })
    );
    store.search_control("disable").unwrap();
    let unavailable = preview(&store);
    assert_eq!(unavailable["availability"], "unverifiable");
    assert_eq!(unavailable["excerpt"], current["excerpt"]);
    let path = dir.path().join("text-reading.zip");
    let request = crate::board_export::WriteRequest::parse(&json!({
        "board": {"boardId":saved["board"]["id"],"expectedVersion":saved["board"]["version"],"publication":{}},
        "path":path,
    })).unwrap();
    store
        .board_export_snapshot(&request.board)
        .unwrap()
        .write_zip(request)
        .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let html = std::io::read_to_string(zip.by_name("index.html").unwrap()).unwrap();
    assert!(html.contains("暂时无法验证"));
    assert!(html.contains("<blockquote class=\"lines\">😀精确摘录</blockquote>"));
}

#[test]
fn quote_is_durable_after_cache_clear_and_requires_exact_source() {
    let (d, mut s, _, p, body) = fixture();
    let saved = create(&mut s, &p, &body);
    assert_eq!(saved["ref"]["body"]["anchor"]["quote"], "😀精确摘录");
    s.search_control("clear").unwrap();
    let refs = s
        .evidence_read("evidence.list", &json!({"projectId":p["id"]}))
        .unwrap();
    assert_ne!(refs["refs"][0]["validity"], "current");
    assert_eq!(refs["refs"][0]["body"], saved["ref"]["body"]);
    drop(s);
    let s = Store::open(&d.path().join("library")).unwrap();
    assert_eq!(
        s.evidence_read("evidence.list", &json!({"projectId":p["id"]}))
            .unwrap()["total"],
        1
    );
}
#[test]
fn changed_original_never_rebinds_saved_quote() {
    let (_d, mut s, fid, p, body) = fixture();
    let saved = create(&mut s, &p, &body);
    let f = s.file_metadata(&fid).unwrap();
    std::fs::write(&f.path, "新文本，旧句不存在").unwrap();
    let refs = s
        .evidence_read("evidence.list", &json!({"projectId":p["id"]}))
        .unwrap();
    assert_eq!(refs["refs"][0]["validity"], "needs_review");
    assert_eq!(refs["refs"][0]["body"], saved["ref"]["body"]);
    assert!(s
        .evidence_mutate("evidence.create", &json!({"projectId":p["id"],"body":body}))
        .is_err());
}
#[test]
fn forged_quote_range_and_extra_fields_rejected() {
    let (_d, mut s, _, p, body) = fixture();
    let mut bad = json!({"projectId":p["id"],"body":body});
    bad["body"]["anchor"]["quote"] = json!("伪造摘录");
    assert!(s.evidence_mutate("evidence.create", &bad).is_err());
    bad = json!({"projectId":p["id"],"body":body,"sql":"DROP TABLE files"});
    assert!(s.evidence_mutate("evidence.create", &bad).is_err());
    assert_eq!(
        s.conn
            .query_row("SELECT COUNT(*) FROM evidence_refs", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn image_rectangle_bounds_and_kind_are_checked() {
    let (_d, mut s, fid, p, _) = fixture();
    let f = s.file_metadata(&fid).unwrap();
    let mut body = json!({"kind":"image","source":{"fileId":fid,"revision":f.revision,"identity":f.identity},"rect":{"x":0.1,"y":0.1,"width":0.3,"height":0.4}});
    assert!(s
        .evidence_mutate("evidence.create", &json!({"projectId":p["id"],"body":body}))
        .is_err());
    body["rect"]["width"] = json!(1.2);
    let b: Body = serde_json::from_value(body).unwrap();
    assert!(b.check().is_err());
}
#[test]
fn reference_compensation_survives_restart_is_once_and_keeps_snapshot() {
    let (d, mut s, _, p, body) = fixture();
    let saved = create(&mut s, &p, &body);
    drop(s);
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let q = json!({"id":saved["operationId"],"expectedVersion":1});
    s.operation_undo(&q).unwrap();
    assert!(s
        .operation_undo(&q)
        .unwrap_err()
        .starts_with("OPERATION_ALREADY_UNDONE"));
    assert_eq!(
        s.evidence_read("evidence.list", &json!({"projectId":p["id"]}))
            .unwrap()["total"],
        0
    );
    assert_eq!(
        snapshot(&s.conn, saved["ref"]["id"].as_str().unwrap()).unwrap()["body"],
        saved["ref"]["body"]
    );
}
#[test]
fn stale_reference_undo_does_not_overwrite_later_edit() {
    let (_d, mut s, _, p, body) = fixture();
    let saved = create(&mut s, &p, &body);
    s.evidence_mutate(
        "evidence.update",
        &json!({"id":saved["ref"]["id"],"expectedVersion":1,"note":"后续修改","state":"active"}),
    )
    .unwrap();
    assert!(s
        .operation_undo(&json!({"id":saved["operationId"],"expectedVersion":1}))
        .unwrap_err()
        .starts_with("VERSION_CONFLICT"));
    assert_eq!(
        snapshot(&s.conn, saved["ref"]["id"].as_str().unwrap()).unwrap()["note"],
        "后续修改"
    );
}
#[test]
fn project_member_compensation_and_outbox_are_atomic() {
    let (_d, mut s, fid, p, _) = fixture();
    let oid: String = s
        .conn
        .query_row(
            "SELECT id FROM operation_log WHERE project_id=? AND entity_version=2",
            [p["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    s.conn.execute_batch("CREATE TRIGGER fail_comp BEFORE INSERT ON operation_compensations BEGIN SELECT RAISE(ABORT,'forced');END;").unwrap();
    assert!(s
        .operation_undo(&json!({"id":oid,"expectedVersion":2}))
        .is_err());
    assert!(
        crate::projects::member(&s.conn, p["id"].as_str().unwrap(), &fid)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        crate::projects::project(&s.conn, p["id"].as_str().unwrap()).unwrap()["version"],
        2
    );
    s.conn.execute_batch("DROP TRIGGER fail_comp").unwrap();
    s.operation_undo(&json!({"id":oid,"expectedVersion":2}))
        .unwrap();
    assert!(
        crate::projects::member(&s.conn, p["id"].as_str().unwrap(), &fid)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        s.conn
            .query_row("SELECT COUNT(*) FROM index_outbox", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        3
    );
}
#[test]
fn backup_restores_references_operations_and_compensation_guards() {
    let (_d, mut s, _, p, body) = fixture();
    let saved = create(&mut s, &p, &body);
    let path = s.root.join("reference.sqtagbackup");
    s.export_backup(&path).unwrap();
    s.operation_undo(&json!({"id":saved["operationId"],"expectedVersion":1}))
        .unwrap();
    s.restore_backup(&path).unwrap();
    assert_eq!(
        s.evidence_read("evidence.list", &json!({"projectId":p["id"]}))
            .unwrap()["total"],
        1
    );
    s.operation_undo(&json!({"id":saved["operationId"],"expectedVersion":1}))
        .unwrap();
}

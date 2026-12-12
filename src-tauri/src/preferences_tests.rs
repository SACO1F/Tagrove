use super::*;
use crate::fsops;
fn setup() -> (fsops::TmpDir, Store, Value) {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let path = d.path().join("source.txt");
    std::fs::write(&path, "preference source").unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let f=s.conn.query_row("SELECT id,revision,identity FROM files",[],|r|Ok(json!({"kind":"file","fileId":r.get::<_,String>(0)?,"revision":r.get::<_,String>(1)?,"identity":r.get::<_,String>(2)?}))).unwrap();
    let q = json!({"scope":"library","scene":" 展馆 ","dimension":"materials","target":f,"decision":"liked","note":"石材","expectedVersion":0,"expectedScopeVersion":1});
    (d, s, q)
}

#[test]
fn reset_preview_rejects_concurrent_feedback_changes_without_writing() {
    for change in ["insert", "edit", "clear", "replace_same_count"] {
        let (d, mut store, request) = setup();
        store.preferences_put(&request).unwrap();
        let preview = store
            .preferences_reset_preview(&json!({"scope":"library"}))
            .unwrap();
        assert_eq!(
            preview,
            store
                .preferences_reset_preview(&json!({"scope":"library"}))
                .unwrap()
        );
        let mut writer = Store::open(&d.path().join("library")).unwrap();
        let mut changed = request.clone();
        match change {
            "insert" => {
                changed["scene"] = json!("新增");
                writer.preferences_put(&changed).unwrap();
            }
            "edit" => {
                changed["note"] = json!("新的判断理由");
                changed["expectedVersion"] = json!(1);
                writer.preferences_put(&changed).unwrap();
            }
            "clear" => {
                writer
                    .preferences_clear(&clear_request(&request, 1, 1))
                    .unwrap();
            }
            _ => {
                writer
                    .preferences_clear(&clear_request(&request, 1, 1))
                    .unwrap();
                changed["scene"] = json!("替换判断");
                writer.preferences_put(&changed).unwrap();
            }
        }
        let before = writer
            .preferences_list(&json!({"scope":"library"}))
            .unwrap();
        let stale = json!({"scope":"library","expectedScopeVersion":preview["scopeVersion"],"expectedPreviewToken":preview["previewToken"]});
        assert!(
            store
                .preferences_reset(&stale)
                .unwrap_err()
                .starts_with("VERSION_CONFLICT"),
            "{change}"
        );
        assert_eq!(
            store.preferences_list(&json!({"scope":"library"})).unwrap(),
            before
        );
        let fresh = store
            .preferences_reset_preview(&json!({"scope":"library"}))
            .unwrap();
        assert_ne!(preview["previewToken"], fresh["previewToken"]);
        let result = store.preferences_reset(&json!({"scope":"library","expectedScopeVersion":fresh["scopeVersion"],"expectedPreviewToken":fresh["previewToken"]})).unwrap();
        assert_eq!(result["count"], fresh["count"]);
        assert!(store.preferences_reset(&stale).is_err());
    }
}

#[test]
fn reset_preview_is_bound_to_scope_library_and_requires_token() {
    let (_d, mut store, mut request) = setup();
    store.preferences_put(&request).unwrap();
    let library = store
        .preferences_reset_preview(&json!({"scope":"library"}))
        .unwrap();
    let project = store
        .projects_mutate("projects.create", &json!({"name":"独立项目"}))
        .unwrap()["project"]
        .clone();
    let project_id = project["id"].clone();
    store.projects_mutate("projects.members.put", &json!({"projectId":project_id,"fileId":request["target"]["fileId"],"expectedVersion":project["version"],"expectedMemberVersion":0,"intent":"test","state":"reference"})).unwrap();
    request["scope"] = json!("project");
    request["projectId"] = project_id.clone();
    store.preferences_put(&request).unwrap();
    assert_eq!(
        library,
        store
            .preferences_reset_preview(&json!({"scope":"library"}))
            .unwrap()
    );
    assert!(store.preferences_reset(&json!({"scope":"project","projectId":project_id,"expectedScopeVersion":1,"expectedPreviewToken":library["previewToken"]})).is_err());
    for token in [
        Value::Null,
        json!(""),
        json!("x".repeat(64)),
        json!("0".repeat(64)),
    ] {
        assert!(store
            .preferences_reset(
                &json!({"scope":"library","expectedScopeVersion":1,"expectedPreviewToken":token})
            )
            .is_err());
    }
    assert!(store
        .preferences_reset(&json!({"scope":"library","expectedScopeVersion":1}))
        .is_err());
    let (_other_d, mut other, _) = setup();
    assert!(other.preferences_reset(&json!({"scope":"library","expectedScopeVersion":1,"expectedPreviewToken":library["previewToken"]})).is_err());
    assert_eq!(store.preferences_reset(&json!({"scope":"library","expectedScopeVersion":1,"expectedPreviewToken":library["previewToken"]})).unwrap()["count"], 1);
    assert_eq!(
        store
            .preferences_list(&json!({"scope":"project","projectId":project_id}))
            .unwrap()["items"][0]["decision"],
        "liked"
    );
}
#[test]
fn create_update_conflict_and_reopen() {
    let (d, mut s, mut q) = setup();
    assert_eq!(s.preferences_put(&q).unwrap()["version"], 1);
    assert!(s
        .preferences_put(&q)
        .unwrap_err()
        .starts_with("VERSION_CONFLICT:"));
    q["expectedVersion"] = json!(1);
    q["decision"] = json!("unsuitable");
    assert_eq!(s.preferences_put(&q).unwrap()["version"], 2);
    drop(s);
    let s = Store::open(&d.path().join("library")).unwrap();
    crate::db::validate_database(&s.conn).unwrap();
    assert_eq!(
        s.conn
            .query_row("SELECT decision FROM preference_feedback", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "unsuitable"
    );
    assert_eq!(
        s.conn
            .query_row("SELECT favorite FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn invalid_inputs_and_stale_sources_do_not_write() {
    let (_d, mut s, q) = setup();
    for (key, value) in [
        ("dimension", json!("unknown")),
        ("decision", json!("accepted")),
        ("scope", json!("implicit")),
        ("scene", json!(" ")),
        ("note", json!("x".repeat(4097))),
        ("expectedVersion", json!(-1)),
    ] {
        let mut bad = q.clone();
        bad[key] = value;
        assert!(s.preferences_put(&bad).is_err());
    }
    let path: String = s
        .conn
        .query_row("SELECT path FROM files", [], |r| r.get(0))
        .unwrap();
    std::fs::write(path, "changed source with new revision").unwrap();
    assert!(s.preferences_put(&q).is_err());
    assert_eq!(
        s.conn
            .query_row("SELECT count(*) FROM preference_scopes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[test]
fn scope_versions_and_failed_sql_roll_back() {
    let (_d, mut s, q) = setup();
    s.conn.execute_batch("CREATE TRIGGER reject_preference BEFORE INSERT ON preference_feedback BEGIN SELECT RAISE(ABORT,'test'); END").unwrap();
    assert!(s.preferences_put(&q).is_err());
    assert_eq!(
        s.conn
            .query_row("SELECT count(*) FROM preference_scopes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    s.conn.execute_batch("DROP TRIGGER reject_preference; INSERT INTO preference_scopes VALUES('library',NULL,2)").unwrap();
    assert!(s
        .preferences_put(&q)
        .unwrap_err()
        .starts_with("VERSION_CONFLICT:"));
}
#[test]
fn migration_protects_v18_and_rejects_weakened_schema() {
    let (d, s, _) = setup();
    crate::branches::storage::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE preference_feedback;DROP TABLE preference_scopes;DELETE FROM schema_migrations WHERE version=19;PRAGMA user_version=18").unwrap();
    drop(s);
    let s = Store::open(&d.path().join("library")).unwrap();
    let backup = std::fs::read_dir(d.path().join("library/backups"))
        .unwrap()
        .filter_map(|e| e.ok())
        .find(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("before-preferences-schema-v18-")
        })
        .unwrap();
    let saved = Connection::open(backup.path()).unwrap();
    assert_eq!(
        saved
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        18
    );
    crate::db::validate_database(&saved).unwrap();
    s.conn.execute_batch("DROP TABLE preference_feedback;CREATE TABLE preference_feedback(scene TEXT,target_json TEXT)").unwrap();
    assert!(crate::db::validate_database(&s.conn).is_err());
}

#[test]
fn project_and_scene_isolation_and_archived_membership() {
    let (_d, mut s, mut q) = setup();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"展馆"}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":q["target"]["fileId"],"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
    s.preferences_put(&q).unwrap();
    q["scope"] = json!("project");
    q["projectId"] = p["id"].clone();
    q["decision"] = json!("unsuitable");
    s.preferences_put(&q).unwrap();
    q["scene"] = json!("住宅");
    s.preferences_put(&q).unwrap();
    assert_eq!(
        s.conn
            .query_row("SELECT count(*) FROM preference_feedback", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        3
    );
    s.conn
        .execute(
            "UPDATE projects SET state='archived' WHERE id=?",
            [p["id"].as_str().unwrap()],
        )
        .unwrap();
    q["expectedVersion"] = json!(1);
    assert!(s.preferences_put(&q).is_err());
}
#[test]
fn image_reference_snapshot_and_version_are_distinct_from_file() {
    let (d, mut s, mut q) = setup();
    let path = d.path().join("image.png");
    image::RgbImage::new(8, 8).save(&path).unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let (fid, rev, identity): (String, String, String) = s
        .conn
        .query_row(
            "SELECT id,revision,identity FROM files WHERE kind='image'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"区域"}))
        .unwrap()["project"]
        .clone();
    let body = json!({"kind":"image","source":{"fileId":fid,"revision":rev,"identity":identity},"rect":{"x":0.0,"y":0.0,"width":0.5,"height":0.5}});
    s.conn
        .execute(
            "INSERT INTO evidence_refs VALUES('r',?,?,?,'','active',1,1,1)",
            params![p["id"].as_str(), fid, body.to_string()],
        )
        .unwrap();
    q["target"] =
        json!({"kind":"imageReference","referenceId":"r","referenceVersion":1,"body":body});
    s.preferences_put(&q).unwrap();
    s.conn
        .execute("UPDATE evidence_refs SET version=2 WHERE id='r'", [])
        .unwrap();
    assert_eq!(
        s.preferences_list(&json!({"scope":"library"})).unwrap()["items"][0]["sourceStatus"],
        "stale"
    );
    q["expectedVersion"] = json!(1);
    assert!(s.preferences_put(&q).is_err());
    q["target"] = json!({"kind":"file","fileId":fid,"revision":rev,"identity":identity});
    q["expectedVersion"] = json!(0);
    s.preferences_put(&q).unwrap();
    s.conn
        .execute("DELETE FROM files WHERE id=?", [fid])
        .unwrap();
    crate::db::validate_database(&s.conn).unwrap();
    assert_eq!(
        s.conn
            .query_row("SELECT count(*) FROM preference_feedback", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        2
    );
}

#[test]
fn complete_backup_restores_preferences_in_another_directory() {
    let (d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    let backup = d.path().join("preferences.sqtagbackup");
    s.export_backup(&backup).unwrap();
    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(
        receiver
            .conn
            .query_row("SELECT note FROM preference_feedback", [], |r| r
                .get::<_, String>(0))
            .unwrap(),
        "石材"
    );
    crate::db::validate_database(&receiver.conn).unwrap();
}

#[test]
fn transfer_refuses_to_silently_omit_feedback() {
    let (_d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    assert!(s
        .transfer_plan(&json!({"ids":[q["target"]["fileId"]]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_PREFERENCE_UNSUPPORTED:"));
}

fn clear_request(q: &Value, version: i64, scope_version: i64) -> Value {
    let mut q = q.clone();
    q.as_object_mut().unwrap().remove("decision");
    q.as_object_mut().unwrap().remove("note");
    q["expectedVersion"] = json!(version);
    q["expectedScopeVersion"] = json!(scope_version);
    q
}
#[test]
fn clearing_keeps_versions_and_removes_reasons_even_if_source_is_missing() {
    let (_d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    let path: String = s
        .conn
        .query_row("SELECT path FROM files", [], |r| r.get(0))
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        s.preferences_clear(&clear_request(&q, 1, 1)).unwrap()["version"],
        2
    );
    assert!(s.preferences_clear(&clear_request(&q, 1, 1)).is_err());
    let list = s.preferences_list(&json!({"scope":"library"})).unwrap();
    assert_eq!(list["items"][0]["state"], "cleared");
    assert_eq!(list["items"][0]["note"], "");
    assert_eq!(list["items"][0]["sourceStatus"], "missing");
    crate::db::validate_database(&s.conn).unwrap();
}
#[test]
fn clear_then_recreate_is_monotonic_and_old_windows_cannot_write() {
    let (_d, mut s, mut q) = setup();
    s.preferences_put(&q).unwrap();
    s.preferences_clear(&clear_request(&q, 1, 1)).unwrap();
    q["expectedVersion"] = json!(0);
    assert!(s.preferences_put(&q).is_err());
    q["expectedVersion"] = json!(1);
    assert!(s.preferences_put(&q).is_err());
    q["expectedVersion"] = json!(2);
    assert_eq!(s.preferences_put(&q).unwrap()["version"], 3);
}
#[test]
fn reset_invalidates_unopened_targets_and_old_pagination_without_writing_preview() {
    let (_d, mut s, mut q) = setup();
    let preview = s
        .preferences_reset_preview(&json!({"scope":"library"}))
        .unwrap();
    assert_eq!(preview["scopeVersion"], 1);
    assert_eq!(preview["count"], 0);
    assert_eq!(preview["previewToken"].as_str().unwrap().len(), 64);
    assert_eq!(
        s.conn
            .query_row("SELECT count(*) FROM preference_scopes", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        0
    );
    s.preferences_put(&q).unwrap();
    q["scene"] = json!("住宅");
    s.preferences_put(&q).unwrap();
    let list = s
        .preferences_list(&json!({"scope":"library","limit":1}))
        .unwrap();
    let reset = s
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .unwrap();
    assert_eq!(reset, json!({"scopeVersion":2,"count":2}));
    assert!(s
        .preferences_list(&json!({"scope":"library","limit":1,"cursor":list["nextCursor"]}))
        .is_err());
    q["scene"] = json!("从未评价");
    assert!(s.preferences_put(&q).is_err());
    q["expectedScopeVersion"] = json!(2);
    assert_eq!(s.preferences_put(&q).unwrap()["version"], 1);
    assert!(s
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .is_err());
    q["scene"] = json!("住宅");
    q["expectedVersion"] = json!(2);
    assert_eq!(s.preferences_put(&q).unwrap()["version"], 3);
}
#[test]
fn list_is_bounded_filtered_and_uses_stable_keys() {
    let (_d, mut s, mut q) = setup();
    for i in 0..53 {
        q["scene"] = json!(format!("scene-{i:02}"));
        s.preferences_put(&q).unwrap();
    }
    let page = s.preferences_list(&json!({"scope":"library"})).unwrap();
    assert_eq!(page["items"].as_array().unwrap().len(), 50);
    let tail = s
        .preferences_list(&json!({"scope":"library","cursor":page["nextCursor"]}))
        .unwrap();
    assert_eq!(tail["items"].as_array().unwrap().len(), 3);
    assert!(tail["nextCursor"].is_null());
    assert_eq!(tail["items"][0]["scene"], "scene-50");
    let filtered = s
        .preferences_list(&json!({"scope":"library","scene":" scene-03 ","dimension":"materials"}))
        .unwrap();
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    assert!(s
        .preferences_list(
            &json!({"scope":"library","scene":"scene-03","cursor":page["nextCursor"]})
        )
        .is_err());
    for limit in [0, 51, -1] {
        assert!(s
            .preferences_list(&json!({"scope":"library","limit":limit}))
            .is_err());
    }
    assert!(s
        .preferences_list(&json!({"scope":"library","dimension":"bad"}))
        .is_err());
}
#[test]
fn reset_one_scope_preserves_other_projects_and_favorites() {
    let (_d, mut s, mut q) = setup();
    s.preferences_put(&q).unwrap();
    let mut projects = Vec::new();
    for name in ["A", "B"] {
        let p = s
            .projects_mutate("projects.create", &json!({"name":name}))
            .unwrap()["project"]
            .clone();
        s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":q["target"]["fileId"],"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"","state":"adopted"})).unwrap();
        q["scope"] = json!("project");
        q["projectId"] = p["id"].clone();
        q["decision"] = json!(if name == "A" { "liked" } else { "unsuitable" });
        s.preferences_put(&q).unwrap();
        projects.push(p);
    }
    s.conn.execute("UPDATE files SET favorite=1", []).unwrap();
    s.preferences_reset_previewed(
        &json!({"scope":"project","projectId":projects[0]["id"],"expectedScopeVersion":1}),
    )
    .unwrap();
    assert_eq!(
        s.preferences_list(&json!({"scope":"project","projectId":projects[1]["id"]}))
            .unwrap()["items"][0]["decision"],
        "unsuitable"
    );
    assert_eq!(
        s.preferences_list(&json!({"scope":"library"})).unwrap()["items"][0]["decision"],
        "liked"
    );
    assert_eq!(
        s.conn
            .query_row(
                "SELECT count(*) FROM project_files WHERE state='adopted'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
    assert_eq!(
        s.conn
            .query_row("SELECT favorite FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    s.conn
        .execute(
            "UPDATE projects SET state='archived' WHERE id=?",
            [projects[1]["id"].as_str()],
        )
        .unwrap();
    assert!(s
        .preferences_list(&json!({"scope":"project","projectId":projects[1]["id"]}))
        .is_ok());
    assert!(s.preferences_clear(&clear_request(&q, 1, 1)).is_err());
    assert!(s
        .preferences_reset_previewed(
            &json!({"scope":"project","projectId":projects[1]["id"],"expectedScopeVersion":1})
        )
        .is_err());
}
#[test]
fn reset_is_atomic_and_empty_scope_still_invalidates_forms() {
    let (_d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    s.conn.execute_batch("CREATE TRIGGER reject_reset BEFORE UPDATE ON preference_scopes BEGIN SELECT RAISE(ABORT,'test'); END").unwrap();
    assert!(s
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .is_err());
    assert_eq!(
        s.preferences_list(&json!({"scope":"library"})).unwrap()["items"][0]["decision"],
        "liked"
    );
    s.conn.execute_batch("DROP TRIGGER reject_reset").unwrap();
    s.preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .unwrap();
    assert_eq!(
        s.preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":2}))
            .unwrap(),
        json!({"scopeVersion":3,"count":0})
    );
    assert!(s.preferences_put(&q).is_err());
    crate::db::validate_database(&s.conn).unwrap();
}
#[test]
fn independent_connections_reject_stale_clear_and_reset_and_reopen_tombstones() {
    let (d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    let mut other = Store::open(&d.path().join("library")).unwrap();
    s.preferences_clear(&clear_request(&q, 1, 1)).unwrap();
    assert!(other.preferences_clear(&clear_request(&q, 1, 1)).is_err());
    other
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .unwrap();
    assert!(s.preferences_put(&q).is_err());
    drop(s);
    drop(other);
    let s = Store::open(&d.path().join("library")).unwrap();
    let list = s.preferences_list(&json!({"scope":"library"})).unwrap();
    assert_eq!(list["scopeVersion"], 2);
    assert_eq!(list["items"][0]["version"], 2);
    assert_eq!(list["items"][0]["note"], "");
}
#[test]
fn list_reports_changed_sources_without_rebinding_snapshots() {
    let (_d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    let original = s.preferences_list(&json!({"scope":"library"})).unwrap();
    assert_eq!(original["items"][0]["sourceStatus"], "current");
    let path: String = s
        .conn
        .query_row("SELECT path FROM files", [], |r| r.get(0))
        .unwrap();
    std::fs::write(path, "different current content").unwrap();
    let list = s.preferences_list(&json!({"scope":"library"})).unwrap();
    assert_eq!(list["items"][0]["sourceStatus"], "stale");
    assert_eq!(list["items"][0]["target"], original["items"][0]["target"]);
}

#[test]
fn clear_failure_and_version_overflow_are_atomic() {
    let (_d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    s.conn.execute_batch("CREATE TRIGGER reject_clear BEFORE UPDATE ON preference_feedback BEGIN SELECT RAISE(ABORT,'test'); END").unwrap();
    assert!(s.preferences_clear(&clear_request(&q, 1, 1)).is_err());
    assert_eq!(
        s.preferences_list(&json!({"scope":"library"})).unwrap()["items"][0]["note"],
        "石材"
    );
    s.conn
        .execute_batch(
            "DROP TRIGGER reject_clear;UPDATE preference_feedback SET version=9223372036854775807",
        )
        .unwrap();
    assert!(s
        .preferences_clear(&clear_request(&q, i64::MAX, 1))
        .is_err());
    assert!(s
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .is_err());
    let preview = s
        .preferences_reset_preview(&json!({"scope":"library"}))
        .unwrap();
    assert_eq!(preview["scopeVersion"], 1);
    assert_eq!(preview["count"], 1);
    s.conn.execute_batch("UPDATE preference_feedback SET version=1;UPDATE preference_scopes SET version=9223372036854775807").unwrap();
    assert!(s
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":i64::MAX}))
        .is_err());
    crate::db::validate_database(&s.conn).unwrap();
}

#[path = "preferences_handoff_tests.rs"]
mod handoff;

#[test]
fn editor_lookup_reads_exact_versions_and_does_not_create_records() {
    let (_d, mut s, mut q) = setup();
    let mut lookup = q.clone();
    for key in [
        "decision",
        "note",
        "expectedVersion",
        "expectedScopeVersion",
    ] {
        lookup.as_object_mut().unwrap().remove(key);
    }
    let blank = s.preferences_get(&lookup).unwrap();
    assert!(blank["feedback"].is_null());
    assert_eq!(blank["scopeVersion"], 1);
    assert_eq!(blank["sourceStatus"], "current");
    assert_eq!(rows_count(&s), 0);
    s.preferences_put(&q).unwrap();
    let prepared = s.preferences_get(&lookup).unwrap();
    assert_eq!(prepared["feedback"]["version"], 1);
    assert_eq!(prepared["feedback"]["note"], "石材");
    q["expectedVersion"] = json!(1);
    q["decision"] = json!("unsuitable");
    s.preferences_put(&q).unwrap();
    q["expectedVersion"] = prepared["feedback"]["version"].clone();
    assert!(s.preferences_put(&q).is_err());
    s.preferences_clear(&clear_request(&q, 2, 1)).unwrap();
    let cleared = s.preferences_get(&lookup).unwrap();
    assert_eq!(cleared["feedback"]["version"], 3);
    assert!(cleared["feedback"]["decision"].is_null());
    assert_eq!(cleared["feedback"]["note"], "");
    assert_eq!(
        s.preferences_list(&json!({"scope":"library"})).unwrap()["items"][0]["fileName"],
        "source.txt"
    );
}
fn rows_count(s: &Store) -> i64 {
    s.conn
        .query_row("SELECT count(*) FROM preference_scopes", [], |r| r.get(0))
        .unwrap()
}
#[test]
fn editor_lookup_rejects_invalid_scope_target_and_filters() {
    let (_d, s, mut q) = setup();
    for key in [
        "decision",
        "note",
        "expectedVersion",
        "expectedScopeVersion",
    ] {
        q.as_object_mut().unwrap().remove(key);
    }
    for (key, value) in [
        ("dimension", json!("unknown")),
        ("scene", json!(" ")),
        ("scope", json!("automatic")),
        ("projectId", json!("not-allowed-on-library")),
        ("target", json!({"kind":"textReference"})),
    ] {
        let mut invalid = q.clone();
        invalid[key] = value;
        assert!(s.preferences_get(&invalid).is_err());
    }
    assert_eq!(rows_count(&s), 0);
}

#[test]
#[ignore = "Explicit synthetic S05 library fixture under repository qa only"]
fn explicit_s05_desktop_fixture() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|path| {
            path.join("package.json").is_file() && path.join("src-tauri/Cargo.toml").is_file()
        })
        .expect("Repository workspace required for isolated fixture")
        .canonicalize()
        .unwrap();
    let run = workspace.join("qa/preferences-s05");
    std::fs::create_dir_all(&run).unwrap();
    let root = run.join("library");
    assert!(!root.exists(), "Use a fresh S05 fixture directory");
    let mut s = Store::open(&root).unwrap();
    let source = run.join("展馆入口.txt");
    std::fs::write(&source, "展馆入口采用混凝土与木材，雨棚覆盖等候空间。").unwrap();
    s.add_file_with_ai(&fsops::inspect(&source).unwrap(), false)
        .unwrap();
    let fid: String = s
        .conn
        .query_row(
            "SELECT id FROM files WHERE name='展馆入口.txt'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let mut projects = vec![];
    for name in ["展馆设计", "住宅入口"] {
        let p = s
            .projects_mutate("projects.create", &json!({"name":name}))
            .unwrap()["project"]
            .clone();
        s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"研究材料与遮蔽","state":"adopted"})).unwrap();
        projects.push(p);
    }
    let image = run.join("入口区域.png");
    image::RgbImage::from_pixel(64, 64, image::Rgb([80, 120, 100]))
        .save(&image)
        .unwrap();
    s.add_file_with_ai(&fsops::inspect(&image).unwrap(), false)
        .unwrap();
    let (image_id, rev, identity): (String, String, String) = s
        .conn
        .query_row(
            "SELECT id,revision,identity FROM files WHERE kind='image'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let current: i64 = s
        .conn
        .query_row(
            "SELECT version FROM projects WHERE id=?",
            [projects[0]["id"].as_str()],
            |r| r.get(0),
        )
        .unwrap();
    s.projects_mutate("projects.members.put",&json!({"projectId":projects[0]["id"],"fileId":image_id,"expectedVersion":current,"expectedMemberVersion":0,"intent":"比较入口局部","state":"reference"})).unwrap();
    let reference=s.evidence_mutate("evidence.create",&json!({"projectId":projects[0]["id"],"body":{"kind":"image","source":{"fileId":image_id,"revision":rev,"identity":identity},"rect":{"x":0.125,"y":0.25,"width":0.5,"height":0.5}},"note":"入口局部"})).unwrap();
    std::fs::write(run.join("fixture.json"),serde_json::to_vec_pretty(&json!({"root":root,"fileId":fid,"imageId":image_id,"projects":projects,"reference":reference})).unwrap()).unwrap();
    crate::db::validate_database(&s.conn).unwrap();
}

#[test]
#[ignore = "Explicit S05 second-pass preparation of existing synthetic QA library"]
fn explicit_s05_second_pass() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("package.json").is_file() && p.join("src-tauri/Cargo.toml").is_file())
        .unwrap();
    let run = workspace.join("qa/preferences-s05");
    let fixture: Value =
        serde_json::from_slice(&std::fs::read(run.join("fixture.json")).unwrap()).unwrap();
    let mut s = Store::open(&run.join("library")).unwrap();
    let fid = fixture["fileId"].as_str().unwrap();
    let f = s.file_metadata(fid).unwrap();
    let target = json!({"kind":"file","fileId":f.id,"revision":f.revision,"identity":f.identity});
    for (i, decision) in [(0, "liked"), (1, "unsuitable")] {
        let pid = fixture["projects"][i]["id"].as_str().unwrap();
        let scope = json!({"scope":"project","projectId":pid});
        let sv = s.preferences_reset_preview(&scope).unwrap()["scopeVersion"].clone();
        let lookup = json!({"scope":"project","projectId":pid,"scene":"展馆入口","dimension":"overall","target":target});
        let current = s.preferences_get(&lookup).unwrap();
        assert!(
            current["feedback"].is_null(),
            "Second-pass fixture already prepared"
        );
        s.preferences_put(&json!({"scope":"project","projectId":pid,"scene":"展馆入口","dimension":"overall","target":target,"decision":decision,"note":format!("S05 project {i}"),"expectedVersion":0,"expectedScopeVersion":sv})).unwrap();
    }
    for (key, value) in [
        ("language", json!("en")),
        ("theme", json!("dark")),
        ("closeAction", json!("exit")),
    ] {
        s.conn.execute("INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value.to_string()]).unwrap();
    }
    let mut result = json!({"before":[]});
    for p in fixture["projects"].as_array().unwrap() {
        result["before"].as_array_mut().unwrap().push(
            s.preferences_list(&json!({"scope":"project","projectId":p["id"]}))
                .unwrap(),
        );
    }
    std::fs::write(
        run.join("second-pass-before.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    crate::db::validate_database(&s.conn).unwrap();
}

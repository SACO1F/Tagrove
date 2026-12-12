//! Backup/portable handoff boundaries for user-owned preference state.
use super::*;
use std::io::{Read, Write};

fn project(s: &mut Store, q: &Value, name: &str) -> Value {
    let p = s
        .projects_mutate("projects.create", &json!({"name":name}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":q["target"]["fileId"],"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
    p
}
fn rows(s: &Store) -> Value {
    let mut stmt=s.conn.prepare("SELECT scope_id,scene,dimension,target_json,decision,note,version,created_at,updated_at FROM preference_feedback ORDER BY scope_id,scene,dimension,target_json").unwrap();
    let items = stmt
        .query_map([], |r| {
            Ok(json!([
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?
            ]))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    let mut stmt = s
        .conn
        .prepare("SELECT id,project_id,version FROM preference_scopes ORDER BY id")
        .unwrap();
    let scopes = stmt
        .query_map([], |r| {
            Ok(json!([
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, i64>(2)?
            ]))
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    json!({"items":items,"scopes":scopes})
}
fn pack(s: &Store, q: &Value, path: &std::path::Path) {
    let plan = s
        .transfer_plan(&json!({"ids":[q["target"]["fileId"]]}))
        .unwrap();
    let fingerprint = plan.info["fingerprint"].as_str().unwrap().to_string();
    crate::transfer::export(
        plan,
        path,
        &fingerprint,
        &crate::transfer::Control::default(),
    )
    .unwrap();
}
fn read_manifest(path: &std::path::Path) -> String {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}
#[test]
fn backup_preserves_all_scopes_tombstones_and_reset_versions_in_another_directory() {
    let (d, mut s, mut q) = setup();
    let p = project(&mut s, &q, "项目");
    s.preferences_put(&q).unwrap();
    q["scene"] = json!("已清除");
    s.preferences_put(&q).unwrap();
    s.preferences_clear(&clear_request(&q, 1, 1)).unwrap();
    q["scope"] = json!("project");
    q["projectId"] = p["id"].clone();
    s.preferences_put(&q).unwrap();
    s.preferences_reset_previewed(
        &json!({"scope":"project","projectId":p["id"],"expectedScopeVersion":1}),
    )
    .unwrap();
    let old = q.clone();
    q["scene"] = json!("重置后");
    q["expectedScopeVersion"] = json!(2);
    q["note"] = json!("private reason after reset");
    s.preferences_put(&q).unwrap();
    let expected = rows(&s);
    let backup = d.path().join("all.sqtagbackup");
    s.export_backup(&backup).unwrap();
    let root = d.path().join("异目录 restore");
    let mut receiver = Store::open(&root).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(rows(&receiver), expected);
    assert!(receiver.preferences_put(&old).is_err());
    drop(receiver);
    let receiver = Store::open(&root).unwrap();
    assert_eq!(rows(&receiver), expected);
    crate::db::validate_database(&receiver.conn).unwrap();
}
#[test]
fn schema18_backup_restores_and_migrates_without_fabricated_preferences() {
    let (d, s, q) = setup();
    crate::branches::storage::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE preference_feedback;DROP TABLE preference_scopes;DELETE FROM schema_migrations WHERE version=19;PRAGMA user_version=18").unwrap();
    let backup = d.path().join("old.sqtagbackup");
    s.export_backup(&backup).unwrap();
    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(
        receiver
            .conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        crate::db::CURRENT_SCHEMA_VERSION
    );
    assert_eq!(rows(&receiver), json!({"items":[],"scopes":[]}));
    let preview = receiver
        .preferences_reset_preview(&json!({"scope":"library"}))
        .unwrap();
    assert_eq!(preview["scopeVersion"], 1);
    assert_eq!(preview["count"], 0);
    receiver.preferences_put(&q).unwrap();
}
fn rewrite_backup(
    original: &std::path::Path,
    path: &std::path::Path,
    manifest: impl Fn(String) -> String,
    db: impl Fn(&Connection),
    scratch: &std::path::Path,
) {
    use sha2::{Digest, Sha256};
    let mut source = zip::ZipArchive::new(std::fs::File::open(original).unwrap()).unwrap();
    let mut bytes = vec![];
    source
        .by_name("metadata.sqlite")
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    std::fs::write(scratch, &bytes).unwrap();
    let conn = Connection::open(scratch).unwrap();
    db(&conn);
    conn.close().unwrap();
    bytes = std::fs::read(scratch).unwrap();
    let checksum = format!("{:x}  metadata.sqlite", Sha256::digest(&bytes));
    let mut text = String::new();
    source
        .by_name("manifest.toml")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    let mut output = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, data) in [
        ("manifest.toml", manifest(text).into_bytes()),
        ("checksums.sha256", checksum.into_bytes()),
        ("metadata.sqlite", bytes),
    ] {
        output
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        output.write_all(&data).unwrap();
    }
    output.finish().unwrap();
}
#[test]
fn future_backup_and_invalid_preference_content_are_rejected_before_overwriting() {
    let (d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    let expected = rows(&s);
    let backup = d.path().join("original.sqtagbackup");
    s.export_backup(&backup).unwrap();
    for label in ["future", "target", "schema"] {
        let path = d.path().join(format!("bad-{label}.sqtagbackup"));
        rewrite_backup(
            &backup,
            &path,
            |text| {
                if label == "future" {
                    let current = crate::db::CURRENT_SCHEMA_VERSION;
                    text.replace(&format!("schema_version = {current}"), &format!("schema_version = {}", current + 1))
                } else {
                    text
                }
            },
            |conn| match label {
                "target" => {
                    conn.execute("UPDATE preference_feedback SET target_json='{}'", [])
                        .unwrap();
                }
                "schema" => {
                    conn.execute_batch("DROP TABLE preference_feedback;CREATE TABLE preference_feedback(scene TEXT,target_json TEXT)").unwrap();
                }
                _ => {}
            },
            &d.path().join(format!("edit-{label}.sqlite")),
        );
        let error = s.restore_backup(&path).unwrap_err();
        assert!(
            error.starts_with(if label == "future" {
                "BACKUP_VERSION_UNSUPPORTED:"
            } else {
                "BACKUP_INVALID:"
            }),
            "{error}"
        );
        assert_eq!(rows(&s), expected);
        assert!(!s.root.join("restore-state.toml").exists());
    }
}
#[test]
fn partial_project_export_refuses_preferences_on_an_omitted_member() {
    let (d, mut s, mut q) = setup();
    let p = project(&mut s, &q, "部分交接");
    let included = q.clone();
    let path = d.path().join("omitted.txt");
    std::fs::write(&path, "omitted source").unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let (fid, revision, identity): (String, String, String) = s
        .conn
        .query_row(
            "SELECT id,revision,identity FROM files WHERE name='omitted.txt'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let version: i64 = s
        .conn
        .query_row(
            "SELECT version FROM projects WHERE id=?",
            [p["id"].as_str()],
            |r| r.get(0),
        )
        .unwrap();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":version,"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
    q["target"] = json!({"kind":"file","fileId":fid,"revision":revision,"identity":identity});
    q["scope"] = json!("project");
    q["projectId"] = p["id"].clone();
    s.preferences_put(&q).unwrap();
    assert!(s
        .transfer_plan(&json!({"ids":[included["target"]["fileId"]]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_PREFERENCE_UNSUPPORTED:"));
    s.preferences_clear(&clear_request(&q, 1, 1)).unwrap();
    let path = d.path().join("partial.sqtagpack");
    pack(&s, &included, &path);
    assert!(!read_manifest(&path).contains("preference"));
}
#[test]
fn shared_package_after_clear_contains_no_reason_and_import_keeps_receiver_preferences() {
    let (d, mut s, q) = setup();
    let plan = s
        .transfer_plan(&json!({"ids":[q["target"]["fileId"]]}))
        .unwrap();
    let old_fingerprint = plan.info["fingerprint"].clone();
    s.preferences_put(&q).unwrap();
    assert!(s
        .transfer_plan(&json!({"ids":[q["target"]["fileId"]]}))
        .is_err());
    s.preferences_clear(&clear_request(&q, 1, 1)).unwrap();
    let path = d.path().join("cleared.sqtagpack");
    pack(&s, &q, &path);
    let manifest = read_manifest(&path);
    assert!(!manifest.contains("石材"));
    assert!(!manifest.contains("preference"));
    assert_eq!(
        s.transfer_plan(&json!({"ids":[q["target"]["fileId"]]}))
            .unwrap()
            .info["fingerprint"],
        old_fingerprint
    );
    let (other, mut receiver, rq) = setup();
    receiver.preferences_put(&rq).unwrap();
    let expected = rows(&receiver);
    let control = crate::transfer::Control::default();
    let preview = crate::transfer::preview(&path, &control).unwrap();
    let destination = other.path().join("received");
    std::fs::create_dir_all(&destination).unwrap();
    let result = receiver
        .import_package(
            &path,
            &destination,
            preview["fingerprint"].as_str().unwrap(),
            &control,
        )
        .unwrap();
    assert_eq!(result["ids"].as_array().unwrap().len(), 1);
    assert_eq!(rows(&receiver), expected);
    crate::db::validate_database(&receiver.conn).unwrap();
}
#[test]
fn reset_versions_survive_backup_without_reappearing_in_shared_export() {
    let (d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    s.preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .unwrap();
    let path = d.path().join("reset.sqtagpack");
    pack(&s, &q, &path);
    assert!(!read_manifest(&path).contains("石材"));
    let backup = d.path().join("reset.sqtagbackup");
    s.export_backup(&backup).unwrap();
    s.restore_backup(&backup).unwrap();
    let preview = s
        .preferences_reset_preview(&json!({"scope":"library"}))
        .unwrap();
    assert_eq!(preview["scopeVersion"], 2);
    assert_eq!(preview["count"], 0);
    assert!(s.preferences_put(&q).is_err());
}
#[test]
fn project_deletion_cleans_its_scope_but_keeps_library_snapshot_after_file_deletion() {
    let (d, mut s, mut q) = setup();
    s.preferences_put(&q).unwrap();
    let p = project(&mut s, &q, "删除项目");
    q["scope"] = json!("project");
    q["projectId"] = p["id"].clone();
    s.preferences_put(&q).unwrap();
    s.conn
        .execute("DELETE FROM projects WHERE id=?", [p["id"].as_str()])
        .unwrap();
    assert_eq!(rows(&s)["scopes"].as_array().unwrap().len(), 1);
    s.conn
        .execute(
            "DELETE FROM files WHERE id=?",
            [q["target"]["fileId"].as_str()],
        )
        .unwrap();
    let before = rows(&s);
    crate::db::validate_database(&s.conn).unwrap();
    let backup = d.path().join("deleted.sqtagbackup");
    s.export_backup(&backup).unwrap();
    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(rows(&receiver), before);
    assert_eq!(
        receiver
            .preferences_list(&json!({"scope":"library"}))
            .unwrap()["items"][0]["sourceStatus"],
        "missing"
    );
}

#[test]
fn image_region_backup_and_portable_rejection_preserve_exact_snapshot() {
    let (d, mut s, mut q) = setup();
    let path = d.path().join("region.png");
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
        .projects_mutate("projects.create", &json!({"name":"区域备份"}))
        .unwrap()["project"]
        .clone();
    let body = json!({"kind":"image","source":{"fileId":fid,"revision":rev,"identity":identity},"rect":{"x":0.125,"y":0.25,"width":0.5,"height":0.5}});
    s.conn
        .execute(
            "INSERT INTO evidence_refs VALUES('region',?,?,?,'','active',1,1,1)",
            params![p["id"].as_str(), fid, body.to_string()],
        )
        .unwrap();
    q["target"] =
        json!({"kind":"imageReference","referenceId":"region","referenceVersion":1,"body":body});
    q["note"] = json!("PRIVATE-REGION-REASON");
    s.preferences_put(&q).unwrap();
    assert!(s
        .transfer_plan(&json!({"ids":[fid]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_PREFERENCE_UNSUPPORTED:"));
    let before = rows(&s);
    let backup = d.path().join("region.sqtagbackup");
    s.export_backup(&backup).unwrap();
    let mut receiver = Store::open(&d.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(rows(&receiver), before);
    assert_eq!(
        receiver
            .preferences_list(&json!({"scope":"library"}))
            .unwrap()["items"][0]["sourceStatus"],
        "current"
    );
    receiver
        .preferences_clear(&clear_request(&q, 1, 1))
        .unwrap();
    let plan = receiver.transfer_plan(&json!({"ids":[fid]})).unwrap();
    let fingerprint = plan.info["fingerprint"].as_str().unwrap().to_string();
    let package = d.path().join("region.sqtagpack");
    crate::transfer::export(
        plan,
        &package,
        &fingerprint,
        &crate::transfer::Control::default(),
    )
    .unwrap();
    let raw = read_manifest(&package);
    assert!(!raw.contains("PRIVATE-REGION-REASON"));
    assert!(!raw.contains("preference"));
}
#[test]
fn future_library_schema_is_rejected_without_changing_preferences() {
    let (d, mut s, q) = setup();
    s.preferences_put(&q).unwrap();
    let before = rows(&s);
    let current = crate::db::CURRENT_SCHEMA_VERSION;
    s.conn.pragma_update(None, "user_version", current + 1).unwrap();
    drop(s);
    let error = Store::open(&d.path().join("library")).err().unwrap();
    assert!(error.starts_with("VERSION_UNSUPPORTED:"), "{error}");
    let conn = Connection::open(d.path().join("library/library.sqlite")).unwrap();
    assert_eq!(
        conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        current + 1
    );
    conn.pragma_update(None, "user_version", current).unwrap();
    drop(conn);
    let s = Store::open(&d.path().join("library")).unwrap();
    assert_eq!(rows(&s), before);
}

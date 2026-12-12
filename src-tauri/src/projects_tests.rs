use super::*;
use crate::fsops;

fn create(s: &mut Store, name: &str) -> Value {
    s.projects_mutate("projects.create", &json!({"name":name,"goal":"目标 🧭"}))
        .unwrap()["project"]
        .clone()
}
fn add_file(s: &mut Store) -> String {
    let path = s.root.parent().unwrap().join("source.md");
    std::fs::write(&path, "# 原文\n原资料保持独立").unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    s.conn
        .query_row("SELECT id FROM files LIMIT 1", [], |r| r.get(0))
        .unwrap()
}
fn put(s: &mut Store, p: &Value, f: &str, state: &str, mv: i64) -> Value {
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":f,"expectedVersion":p["version"],"expectedMemberVersion":mv,"intent":"项目专属用途","state":state})).unwrap()
}
fn count(s: &Store, table: &str) -> i64 {
    s.conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}
pub(super) fn downgrade(conn: &Connection, version: i64) {
    crate::question_matches::drop_schema(&conn);
    conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;DROP TABLE board_edges;DROP TABLE board_nodes;DROP TABLE boards;DELETE FROM schema_migrations WHERE version=11;DROP TABLE operation_compensations;DROP TABLE evidence_operations;DROP TABLE evidence_refs;DELETE FROM schema_migrations WHERE version=10;DROP TABLE memory_events;DROP TABLE memory_ranges;DROP TABLE memory_settings;DELETE FROM schema_migrations WHERE version=9;DROP TABLE index_outbox;DROP TABLE operation_log;DROP TABLE project_files;DROP TABLE projects;").unwrap();
    if version < 4 {
        conn.execute_batch("DROP TABLE capture_receipts;ALTER TABLE files DROP COLUMN web_source;ALTER TABLE files DROP COLUMN web_key;").unwrap();
    }
    if version < 3 {
        conn.execute_batch("DROP TABLE tag_aliases;").unwrap();
    }
    if version < 2 {
        conn.execute_batch("DROP TABLE ai_jobs;ALTER TABLE tags DROP COLUMN created_by;ALTER TABLE file_tags DROP COLUMN source;ALTER TABLE file_tags DROP COLUMN ai_meta;").unwrap();
    }
    conn.execute("DELETE FROM schema_migrations WHERE version>?", [version])
        .unwrap();
    conn.pragma_update(None, "user_version", version).unwrap();
}

#[test]
fn all_supported_legacy_versions_upgrade_and_reopen_without_losing_annotations() {
    for version in 1..=7 {
        let d = fsops::TmpDir::new();
        let root = d.path().join("library");
        let mut s = Store::open(&root).unwrap();
        let fid = add_file(&mut s);
        let tag = s.create_tag("旧标签").unwrap();
        s.conn
            .execute(
                "INSERT INTO file_tags(file_id,tag_id) VALUES(?,?)",
                params![fid, tag.id],
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE files SET note='原有备注',note_key='原有备注' WHERE id=?",
                [&fid],
            )
            .unwrap();
        std::fs::remove_file(root.join("backups/before-projects-schema-v7.sqlite")).unwrap();
        downgrade(&s.conn, version);
        drop(s);
        let mut s = Store::open(&root).unwrap();
        s.validate().unwrap();
        assert_eq!(s.file(&fid).unwrap().note, "原有备注");
        assert!(s
            .file(&fid)
            .unwrap()
            .tags
            .iter()
            .any(|t| t.name == "旧标签"));
        let snapshot =
            Connection::open(root.join("backups/before-projects-schema-v7.sqlite")).unwrap();
        assert_eq!(
            snapshot
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            7
        );
        let p = create(&mut s, "升级后项目");
        put(&mut s, &p, &fid, "adopted", 0);
        drop(s);
        let s = Store::open(&root).unwrap();
        assert_eq!(
            s.conn
                .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                .unwrap(),
            crate::db::CURRENT_SCHEMA_VERSION
        );
        assert_eq!(
            s.projects_read("projects.get", &json!({"id":p["id"]}))
                .unwrap()["members"][0]["state"],
            "adopted"
        );
    }
}
#[test]
fn failed_migration_rolls_back_schema_and_retains_version_seven() {
    let d = fsops::TmpDir::new();
    let s = Store::open(&d.path().join("library")).unwrap();
    downgrade(&s.conn, 7);
    s.conn
        .execute_batch("CREATE TABLE project_files(blocker TEXT);")
        .unwrap();
    assert!(migrate(&s.conn).is_err());
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        7
    );
    assert_eq!(
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='projects'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert_eq!(
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version=8",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
#[test]
fn memberships_are_project_scoped_and_do_not_modify_global_notes_or_file_versions() {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let fid = add_file(&mut s);
    let original = s.file(&fid).unwrap();
    let a = create(&mut s, "项目A");
    let b = create(&mut s, "项目B");
    put(&mut s, &a, &fid, "adopted", 0);
    put(&mut s, &b, &fid, "reference", 0);
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":a["id"]}))
            .unwrap()["members"][0]["state"],
        "adopted"
    );
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":b["id"]}))
            .unwrap()["members"][0]["state"],
        "reference"
    );
    let after = s.file(&fid).unwrap();
    assert_eq!(after.version, original.version);
    assert_eq!(after.note, original.note);
    assert_eq!(after.tags.len(), original.tags.len());
    assert_eq!(count(&s, "operation_log"), 4);
    assert_eq!(count(&s, "index_outbox"), 4);
}
#[test]
fn optimistic_versions_reject_cross_connection_stale_writes_and_member_aba() {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let fid = add_file(&mut s);
    let p = create(&mut s, "并发");
    let mut other = Store::open(&d.path().join("library")).unwrap();
    let first = put(&mut s, &p, &fid, "reference", 0);
    assert!(other
        .projects_mutate(
            "projects.update",
            &json!({"id":p["id"],"expectedVersion":1,"name":"旧修改","goal":"","state":"active"})
        )
        .unwrap_err()
        .starts_with("VERSION_CONFLICT"));
    let removed=s.projects_mutate("projects.members.remove",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":2,"expectedMemberVersion":1})).unwrap();
    let readded = put(&mut s, &removed["project"], &fid, "adopted", 0);
    assert_eq!(readded["member"]["version"], 1);
    assert!(other.projects_mutate("projects.members.remove",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":first["project"]["version"],"expectedMemberVersion":1})).unwrap_err().starts_with("VERSION_CONFLICT"));
    assert_eq!(count(&s, "operation_log"), 4);
}
#[test]
fn journal_and_outbox_failures_roll_back_the_entire_business_mutation() {
    for table in ["operation_log", "index_outbox"] {
        let d = fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let fid = add_file(&mut s);
        let p = create(&mut s, "原项目");
        s.conn.execute_batch(&format!("CREATE TEMP TRIGGER fail_project_write BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT,'injected failure'); END;")).unwrap();
        assert!(s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":1,"expectedMemberVersion":0,"intent":"事务失败","state":"adopted"})).is_err());
        assert_eq!(project(&s.conn, p["id"].as_str().unwrap()).unwrap(), p);
        assert_eq!(count(&s, "project_files"), 0);
        assert_eq!(count(&s, "operation_log"), 1);
        assert_eq!(count(&s, "index_outbox"), 1);
        assert!(s
            .projects_mutate("projects.create", &json!({"name":"也应回滚"}))
            .is_err());
        assert_eq!(count(&s, "projects"), 1);
    }
}
#[test]
fn strict_inputs_foreign_keys_unique_members_and_sql_constraints_are_enforced() {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let p = create(&mut s, "合法");
    let fid = add_file(&mut s);
    for v in [
        json!({"name":" "}),
        json!({"name":"坏\n名称"}),
        json!({"name":"字".repeat(121)}),
        json!({"name":"ok","goal":"x".repeat(16385)}),
        json!({"name":"ok","extra":true}),
        json!({"name":"ok","goal":"\0"}),
    ] {
        assert!(s.projects_mutate("projects.create", &v).is_err());
    }
    for (file, state) in [("absent", "reference"), (fid.as_str(), "unknown")] {
        assert!(s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":file,"expectedVersion":1,"expectedMemberVersion":0,"intent":"","state":state})).is_err());
    }
    assert!(s
        .conn
        .execute(
            "INSERT INTO project_files(project_id,file_id,added_at) VALUES(?,'absent',1)",
            [p["id"].as_str().unwrap()]
        )
        .is_err());
    put(&mut s, &p, &fid, "reference", 0);
    assert!(s
        .conn
        .execute(
            "INSERT INTO project_files(project_id,file_id,added_at) VALUES(?,?,1)",
            params![p["id"].as_str().unwrap(), fid]
        )
        .is_err());
    for sql in [
        "UPDATE project_files SET state='bad'",
        "UPDATE projects SET state='bad'",
        "UPDATE projects SET version=0",
        "UPDATE operation_log SET payload_json='[]'",
        "UPDATE index_outbox SET attempts=-1",
    ] {
        assert!(s.conn.execute_batch(sql).is_err(), "{sql}");
    }
    assert_eq!(count(&s, "projects"), 1);
    s.validate().unwrap();
}
#[test]
fn soft_removed_files_keep_membership_and_can_be_explicitly_detached() {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let fid = add_file(&mut s);
    let p = create(&mut s, "保留");
    let added = put(&mut s, &p, &fid, "sleeping", 0);
    let f = s.file(&fid).unwrap();
    s.mutate(
        "files.remove",
        &json!({"ids":[fid],"versions":{&fid:f.version}}),
    )
    .unwrap();
    let detail = s
        .projects_read("projects.get", &json!({"id":p["id"]}))
        .unwrap();
    assert_eq!(detail["members"][0]["removed"], true);
    assert_eq!(detail["members"][0]["intent"], "项目专属用途");
    assert!(s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":2,"expectedMemberVersion":1,"intent":"","state":"adopted"})).unwrap_err().starts_with("FILE_NOT_FOUND"));
    s.undo_last().unwrap();
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap()["members"][0]["removed"],
        false
    );
    s.projects_mutate("projects.members.remove",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":added["project"]["version"],"expectedMemberVersion":1})).unwrap();
    assert_eq!(count(&s, "project_files"), 0);
}
#[test]
fn pagination_archive_and_all_five_member_states_are_persistent() {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let fid = add_file(&mut s);
    let mut p = create(&mut s, "😀 项目");
    for (i, state) in [
        "reference",
        "considering",
        "adopted",
        "rejected",
        "sleeping",
    ]
    .iter()
    .enumerate()
    {
        p = put(&mut s, &p, &fid, state, i as i64)["project"].clone();
    }
    s.projects_mutate("projects.update",&json!({"id":p["id"],"expectedVersion":p["version"],"name":"已归档","goal":"保留目标","state":"archived"})).unwrap();
    for i in 0..5 {
        create(&mut s, &format!("分页{i}"));
    }
    let a = s
        .projects_read("projects.list", &json!({"limit":3}))
        .unwrap();
    let b = s
        .projects_read("projects.list", &json!({"limit":3,"offset":3}))
        .unwrap();
    assert_eq!(a["total"], 6);
    assert!(a["projects"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| !b["projects"].as_array().unwrap().contains(p)));
    assert_eq!(
        s.projects_read("projects.list", &json!({"state":"archived"}))
            .unwrap()["total"],
        1
    );
    assert!(s
        .projects_read("projects.list", &json!({"limit":201}))
        .is_err());
    assert!(s
        .projects_read("projects.get", &json!({"id":p["id"],"state":"active"}))
        .is_err());
}
#[test]
fn full_backup_restores_projects_members_journal_and_outbox_and_old_backups_still_migrate() {
    let d = fsops::TmpDir::new();
    let root = d.path().join("source");
    let mut s = Store::open(&root).unwrap();
    let fid = add_file(&mut s);
    let p = create(&mut s, "备份项目");
    put(&mut s, &p, &fid, "adopted", 0);
    let backup = d.path().join("project.sqtagbackup");
    s.export_backup(&backup).unwrap();
    let mut restored = Store::open(&d.path().join("restored")).unwrap();
    restored.restore_backup(&backup).unwrap();
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap(),
        restored
            .projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap()
    );
    for table in ["operation_log", "index_outbox"] {
        assert_eq!(count(&s, table), count(&restored, table));
    }
    drop(restored);
    let mut restored = Store::open(&d.path().join("restored")).unwrap();
    restored.validate().unwrap();
    downgrade(&s.conn, 7);
    let old = d.path().join("v7.sqtagbackup");
    s.export_backup(&old).unwrap();
    restored.restore_backup(&old).unwrap();
    assert_eq!(count(&restored, "projects"), 0);
    restored.validate().unwrap();
}
#[test]
fn damaged_new_schema_is_rejected_and_project_metadata_is_packaged() {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let fid = add_file(&mut s);
    let p = create(&mut s, "交接范围");
    put(&mut s, &p, &fid, "adopted", 0);
    let plan = s.transfer_plan(&json!({"ids":[fid]})).unwrap();
    assert_eq!(plan.info["projectMemberCount"], 1);
    let fp = plan.info["fingerprint"].as_str().unwrap().to_owned();
    let output = d.path().join("unsupported.sqtagpack");
    crate::transfer::export(plan, &output, &fp, &Default::default()).unwrap();
    let preview=crate::transfer::preview(&output,&Default::default()).unwrap();
    assert_eq!(preview["projectCount"],1);
    assert_eq!(preview["projectMemberCount"],1);
    s.conn
        .execute_batch("DROP INDEX project_files_lookup;")
        .unwrap();
    assert!(s.validate().unwrap_err().starts_with("BACKUP_INVALID"));
    assert!(s
        .export_backup(&d.path().join("invalid.sqtagbackup"))
        .is_err());
}

#[test]
fn backup_manifest_version_or_project_count_mismatch_is_rejected_before_restoring() {
    use std::io::{Read, Write};
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let p = create(&mut s, "不可覆盖");
    let original = d.path().join("original.sqtagbackup");
    s.export_backup(&original).unwrap();
    let current_schema = format!("schema_version = {}", crate::db::CURRENT_SCHEMA_VERSION);
    for (label, from, to) in [
        ("version", current_schema.as_str(), "schema_version = 7"),
        ("count", "project_count = 1", "project_count = 2"),
    ] {
        let mut source = zip::ZipArchive::new(std::fs::File::open(&original).unwrap()).unwrap();
        let path = d.path().join(format!("bad-{label}.sqtagbackup"));
        let mut output = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for name in ["manifest.toml", "checksums.sha256", "metadata.sqlite"] {
            let mut data = vec![];
            source
                .by_name(name)
                .unwrap()
                .read_to_end(&mut data)
                .unwrap();
            if name == "manifest.toml" {
                let text = String::from_utf8(data).unwrap();
                assert!(text.contains(from));
                data = text.replace(from, to).into_bytes();
            }
            output
                .start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            output.write_all(&data).unwrap();
        }
        output.finish().unwrap();
        assert!(s
            .restore_backup(&path)
            .unwrap_err()
            .starts_with("BACKUP_INVALID"));
        assert_eq!(project(&s.conn, p["id"].as_str().unwrap()).unwrap(), p);
        assert!(!s.root.join("restore-state.toml").exists());
    }
}

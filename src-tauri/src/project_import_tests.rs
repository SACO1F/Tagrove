use super::*;
use crate::fsops;
fn setup() -> (fsops::TmpDir, Store, Value, String) {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let path = d.path().join("source.md");
    std::fs::write(&path, "original text").unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let fid: String = s
        .conn
        .query_row("SELECT id FROM files LIMIT 1", [], |r| r.get(0))
        .unwrap();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"导入测试"}))
        .unwrap()["project"]
        .clone();
    (d, s, p, fid)
}
fn commit(s: &Store, plan: &Value) -> Result<Value> {
    s.project_import_commit(&json!({"projectId":plan["projectId"],"source":plan["source"],"expectedVersion":plan["expectedVersion"],"fingerprint":plan["fingerprint"]}))
}
fn clone_files(s: &Store, n: usize) {
    let fid: String = s
        .conn
        .query_row("SELECT id FROM files LIMIT 1", [], |r| r.get(0))
        .unwrap();
    for i in 0..n {
        s.conn.execute("INSERT INTO files(id,path,path_key,parent,name,name_key,extension,kind,bytes,modified,added,revision) SELECT ?,?,?,parent,?,?,'md','text',bytes,modified,added,revision FROM files WHERE id=?",params![format!("clone-{i:04}"),format!("D:/synthetic-clone-{i}.md"),format!("synthetic-key-{i}"),format!("clone-{i:04}.md"),format!("clone-{i:04}.md"),fid]).unwrap();
    }
}
#[test]
fn collection_import_reads_all_pages_and_freezes_members_while_collection_stays_dynamic() {
    let (_d, mut s, p, _fid) = setup();
    clone_files(&s, 149);
    let c=s.collection_save(&json!({"name":"动态集合","query":{"scope":"all","mode":"all","sort":"name","direction":"asc"}})).unwrap();
    let plan = s
        .project_import_preview(
            &json!({"projectId":p["id"],"source":{"kind":"collection","id":c["id"]}}),
        )
        .unwrap();
    assert_eq!(plan["total"], 150);
    assert_eq!(plan["files"].as_array().unwrap().len(), 150);
    let result = commit(&s, &plan).unwrap();
    assert_eq!(result["added"], 150);
    assert_eq!(result["project"]["version"], 151);
    s.conn
        .execute("UPDATE files SET removed_at=1 WHERE id='clone-0000'", [])
        .unwrap();
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap()["total"],
        150
    );
    assert_eq!(
        s.query(&Query {
            scope: "all".into(),
            ..Default::default()
        })
        .unwrap()["total"],
        149
    );
    let raw: String = s
        .conn
        .query_row(
            "SELECT value FROM settings WHERE key='savedCollections'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&raw).unwrap()[0], c);
}
#[test]
fn existing_members_are_not_overwritten_and_duplicate_selection_is_deduplicated() {
    let (_d, mut s, p, fid) = setup();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":fid,"expectedVersion":1,"expectedMemberVersion":0,"intent":"已保存用途","state":"adopted"})).unwrap();
    let plan = s
        .project_import_preview(
            &json!({"projectId":p["id"],"source":{"kind":"selection","ids":[fid,fid]}}),
        )
        .unwrap();
    assert_eq!(plan["total"], 1);
    assert_eq!(plan["existingCount"], 1);
    assert_eq!(commit(&s, &plan).unwrap()["added"], 0);
    let detail = s
        .projects_read("projects.get", &json!({"id":p["id"]}))
        .unwrap();
    assert_eq!(detail["project"]["version"], 2);
    assert_eq!(detail["members"][0]["intent"], "已保存用途");
    assert_eq!(detail["members"][0]["state"], "adopted");
}
#[test]
fn changed_collection_file_or_project_cannot_commit_a_stale_preview() {
    let (_d, mut s, p, fid) = setup();
    let c = s
        .collection_save(&json!({"name":"来源","query":{"scope":"all","mode":"all","sort":"name","direction":"asc"}}))
        .unwrap();
    let request = json!({"projectId":p["id"],"source":{"kind":"collection","id":c["id"]}});
    let old = s.project_import_preview(&request).unwrap();
    s.collection_save(&json!({"id":c["id"],"name":"已改名","query":{"scope":"all","mode":"all","sort":"name","direction":"asc"}}))
        .unwrap();
    assert!(commit(&s, &old)
        .unwrap_err()
        .starts_with("PROJECT_SOURCE_CHANGED"));
    let old = s.project_import_preview(&request).unwrap();
    s.conn
        .execute("UPDATE files SET version=version+1 WHERE id=?", [&fid])
        .unwrap();
    assert!(commit(&s, &old)
        .unwrap_err()
        .starts_with("PROJECT_SOURCE_CHANGED"));
    let old = s.project_import_preview(&request).unwrap();
    s.projects_mutate(
        "projects.update",
        &json!({"id":p["id"],"expectedVersion":1,"name":"修改项目","goal":"","state":"active"}),
    )
    .unwrap();
    assert!(commit(&s, &old)
        .unwrap_err()
        .starts_with("VERSION_CONFLICT"));
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap()["total"],
        0
    );
}
#[test]
fn failed_batch_rolls_back_all_members_versions_journal_and_outbox() {
    let (_d, s, p, fid) = setup();
    clone_files(&s, 1);
    let plan = s
        .project_import_preview(
            &json!({"projectId":p["id"],"source":{"kind":"selection","ids":[fid,"clone-0000"]}}),
        )
        .unwrap();
    s.conn.execute_batch("CREATE TEMP TRIGGER fail_second BEFORE INSERT ON index_outbox WHEN NEW.entity_version=3 BEGIN SELECT RAISE(ABORT,'failure'); END;").unwrap();
    assert!(commit(&s, &plan).is_err());
    let detail = s
        .projects_read("projects.get", &json!({"id":p["id"]}))
        .unwrap();
    assert_eq!(detail["total"], 0);
    assert_eq!(detail["project"]["version"], 1);
    for t in ["operation_log", "index_outbox"] {
        assert_eq!(
            s.conn
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}
#[test]
fn tag_import_preserves_tags_and_import_limit_rejects_truncation() {
    let (_d, mut s, p, fid) = setup();
    let tag = s.create_tag("资料标签").unwrap();
    s.conn
        .execute(
            "INSERT INTO file_tags(file_id,tag_id) VALUES(?,?)",
            params![fid, tag.id],
        )
        .unwrap();
    let request = json!({"projectId":p["id"],"source":{"kind":"tag","id":tag.id}});
    let plan = s.project_import_preview(&request).unwrap();
    commit(&s, &plan).unwrap();
    assert!(s.file(&fid).unwrap().tags.iter().any(|t| t.id == tag.id));
    clone_files(&s, 1000);
    let c = s
        .collection_save(&json!({"name":"超量集合","query":{"scope":"all","mode":"all","sort":"name","direction":"asc"}}))
        .unwrap();
    assert!(s
        .project_import_preview(
            &json!({"projectId":p["id"],"source":{"kind":"collection","id":c["id"]}})
        )
        .unwrap_err()
        .starts_with("PROJECT_IMPORT_LIMIT"));
    assert!(s
        .project_import_preview(
            &json!({"projectId":p["id"],"source":{"kind":"selection","ids":[]}})
        )
        .is_err());
    s.conn
        .execute("DELETE FROM file_tags WHERE tag_id=?", [&tag.id])
        .unwrap();
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap()["total"],
        1
    );
}

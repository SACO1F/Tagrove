use crate::{boards_store, db::Store, model::*};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
fn fixture() -> (crate::fsops::TmpDir, Store, Value, Value) {
    let d = crate::fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"研究"}))
        .unwrap()["project"]
        .clone();
    let b = s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":p["id"],"title":"比较板"}),
        )
        .unwrap()["board"]
        .clone();
    (d, s, p, b)
}
fn node(id: &str) -> Value {
    json!({"id":id,"version":1,"x":0,"y":0,"width":240,"height":160,"parentId":null,"content":{"kind":"text","text":"说明"}})
}
fn apply(s: &mut Store, b: &Value, changes: Value) -> Result<Value> {
    s.boards_mutate(
        "boards.apply",
        &json!({"boardId":b["id"],"expectedVersion":b["version"],"changes":changes}),
    )
    .map(|v| v["board"].clone())
}
fn put(n: Value) -> Value {
    json!({"op":"putNode","expectedVersion":0,"node":n})
}
fn get(s: &Store, b: &Value) -> Value {
    s.boards_read("boards.get", &json!({"boardId":b["id"]}))
        .unwrap()["board"]
        .clone()
}
fn to_v10(s: &Store) {
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;DROP TABLE board_edges;DROP TABLE board_nodes;DROP TABLE boards;DELETE FROM schema_migrations WHERE version=11;PRAGMA user_version=10;").unwrap();
}
#[test]
fn boards_reopen_and_backup_restore_preserve_complete_graph() {
    let (d, mut s, _p, b) = fixture();
    let a=apply(&mut s,&b,json!([put(node("a")),put(node("b")),{"op":"putEdge","expectedVersion":0,"edge":{"id":"e","version":1,"source":"a","target":"b","relation":"contrasts","label":"差异"}}])).unwrap();
    s.validate().unwrap();
    drop(s);
    let mut s = Store::open(&d.path().join("library")).unwrap();
    assert_eq!(get(&s, &b), a);
    let backup = d.path().join("board.sqtagbackup");
    s.export_backup(&backup).unwrap();
    apply(&mut s, &a, json!([{"op":"rename","title":"临时变化"}])).unwrap();
    s.restore_backup(&backup).unwrap();
    assert_eq!(get(&s, &b), a);
    let mut receiver = Store::open(&d.path().join("restored")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(get(&receiver, &b), a);
    receiver.validate().unwrap();
}
#[test]
fn stale_connections_conflict_and_sql_failure_rolls_back_every_row() {
    let (d, mut a, _p, b) = fixture();
    let mut other = Store::open(&d.path().join("library")).unwrap();
    let next = apply(&mut a, &b, json!([put(node("a"))])).unwrap();
    assert!(apply(&mut other, &b, json!([put(node("stale"))]))
        .unwrap_err()
        .starts_with("BOARD_CONFLICT"));
    assert_eq!(get(&other, &b), next);
    a.conn.execute_batch("CREATE TEMP TRIGGER fail_node BEFORE INSERT ON board_nodes WHEN NEW.id='fail' BEGIN SELECT RAISE(ABORT,'synthetic failure');END;").unwrap();
    assert!(apply(&mut a, &next, json!([put(node("good")), put(node("fail"))])).is_err());
    assert_eq!(get(&a, &b), next);
}
#[test]
fn unchanged_cards_are_not_rewritten_and_explicit_removals_are_atomic() {
    let (_d, mut s, _p, b) = fixture();
    let next = apply(&mut s, &b, json!([put(node("a")), put(node("b"))])).unwrap();
    s.conn.execute_batch("CREATE TEMP TRIGGER forbid_unchanged BEFORE UPDATE ON board_nodes WHEN OLD.id='b' BEGIN SELECT RAISE(ABORT,'unchanged row rewritten');END;").unwrap();
    let mut n = next["nodes"]["a"].clone();
    n["version"] = json!(2);
    n["x"] = json!(100);
    let moved = apply(
        &mut s,
        &next,
        json!([{"op":"putNode","expectedVersion":1,"node":n}]),
    )
    .unwrap();
    assert_eq!(moved["nodes"]["b"]["version"], 1);
    let cleared=apply(&mut s,&moved,json!([{"op":"removeNode","id":"a","expectedVersion":2},{"op":"removeNode","id":"b","expectedVersion":1}])).unwrap();
    assert_eq!(cleared["nodes"], json!({}));
}
fn image_ref(s: &mut Store, d: &crate::fsops::TmpDir, p: &Value) -> Value {
    let path = d.path().join(format!("{}.png", id()));
    image::RgbImage::from_pixel(12, 10, image::Rgb([40, 90, 150]))
        .save(&path)
        .unwrap();
    s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let f: String = s
        .conn
        .query_row(
            "SELECT id FROM files WHERE path=?",
            [path.to_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":f,"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"依据","state":"reference"})).unwrap();
    let source = s
        .evidence_read("evidence.document", &json!({"fileId":f}))
        .unwrap()["source"]
        .clone();
    s.evidence_mutate("evidence.create",&json!({"projectId":p["id"],"body":{"kind":"image","source":source,"rect":{"x":0,"y":0,"width":0.5,"height":1}},"note":"出处"})).unwrap()["ref"].clone()
}
#[test]
fn board_export_snapshot_matches_saved_graph_and_preserves_unavailable_sources() {
    let (dir, mut store, project, board) = fixture();
    let reference = image_ref(&mut store, &dir, &project);
    let reference_id = reference["id"].as_str().unwrap();
    let file = store
        .file_metadata(reference["fileId"].as_str().unwrap())
        .unwrap();
    let mut first = node("a");
    first["content"] = json!({"kind":"reference","referenceId":reference_id});
    let mut second = first.clone();
    second["id"] = json!("b");
    let saved = apply(&mut store, &board, json!([
        put(first), put(second),
        {"op":"putEdge","expectedVersion":0,"edge":{"id":"e","version":1,"source":"a","target":"b","relation":"supports","label":"并置"}}
    ])).unwrap();
    let preview = |board: &Value| {
        store.boards_read(
            "boards.exportPreview",
            &json!({
                "boardId":board["id"], "expectedVersion":board["version"]
            }),
        )
    };
    assert!(preview(&board).unwrap_err().starts_with("BOARD_CONFLICT:"));
    let current = preview(&saved).unwrap();
    assert_eq!(current["board"], saved);
    let manifest = &current["manifest"];
    assert_eq!(manifest["boardVersion"], saved["version"]);
    assert_eq!(manifest["document"], "README.md");
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["sources"].as_object().unwrap().len(), 1);
    let source = &manifest["sources"][reference_id];
    assert_eq!(
        source,
        &json!({
            "status":"saved","availability":"current","referenceVersion":1,
            "sourceName":file.name,"sourceRevision":file.revision,"note":"出处",
            "excerpt":{"kind":"image","rect":{"x":0.0,"y":0.0,"width":0.5,"height":1.0}}
        })
    );
    assert_eq!(preview(&saved).unwrap(), current);
    assert!(!current.to_string().contains(&file.id));

    std::fs::write(&file.path, "new revision").unwrap();
    let stale = preview(&saved).unwrap();
    let stale = &stale["manifest"]["sources"][reference_id];
    assert_eq!(stale["availability"], "needsReview");
    assert_eq!(stale["sourceRevision"], source["sourceRevision"]);
    assert_eq!(stale["excerpt"], source["excerpt"]);
    std::fs::remove_file(&file.path).unwrap();
    assert_eq!(
        preview(&saved).unwrap()["manifest"]["sources"][reference_id]["availability"],
        "sourceMissing"
    );

    store
        .conn
        .execute(
            "UPDATE evidence_refs SET file_id=NULL WHERE id=?",
            [reference_id],
        )
        .unwrap();
    let unlinked = preview(&saved).unwrap();
    assert_eq!(
        unlinked["manifest"]["sources"][reference_id]["availability"],
        "sourceMissing"
    );
    assert!(unlinked["manifest"]["sources"][reference_id]["sourceName"].is_null());
    store
        .conn
        .execute(
            "UPDATE evidence_refs SET state='deleted' WHERE id=?",
            [reference_id],
        )
        .unwrap();
    assert_eq!(
        preview(&saved).unwrap()["manifest"]["sources"][reference_id],
        json!({"status":"referenceMissing"})
    );
    assert_eq!(get(&store, &saved), saved);
}

#[test]
fn board_export_zip_extracts_offline_with_exact_selected_image_and_safe_markdown() {
    use sha2::{Digest, Sha256};
    use std::{fs, io::Cursor};

    let (dir, mut store, project, board) = fixture();
    let reference = image_ref(&mut store, &dir, &project);
    let reference_id = reference["id"].as_str().unwrap();
    let file = store
        .file_metadata(reference["fileId"].as_str().unwrap())
        .unwrap();
    let original = fs::read(&file.path).unwrap();
    let mut group = node("a-group");
    group["content"] = json!({"kind":"group","title":"建筑"});
    let mut card = node("b-text");
    card["parentId"] = json!("a-group");
    card["content"]["text"] =
        json!("第一行\r\n<script>坏内容</script>\n![外部](https://example.invalid/image.png)");
    let mut image = node("c-image");
    image["content"] = json!({"kind":"reference","referenceId":reference_id});
    let saved = apply(&mut store, &board, json!([
        put(group),put(card),put(image),
        {"op":"putEdge","expectedVersion":0,"edge":{"id":"e","version":1,"source":"b-text","target":"c-image","relation":"supports","label":"实地记录"}}
    ])).unwrap();
    let make_request = |filename: &str, selection: Value| {
        crate::board_export::WriteRequest::parse(&json!({
            "board":{"boardId":saved["id"],"expectedVersion":saved["version"]},
            "path":dir.path().join(filename),"imageReferenceIds":selection
        }))
        .unwrap()
    };
    let export = |filename, selection| {
        let request = make_request(filename, selection);
        store
            .board_export_snapshot(&request.board)?
            .write_zip(request)
    };
    let selected = json!([reference_id, reference_id]);
    let result = export("reading.zip", selected.clone()).unwrap();
    assert_eq!(result["imageCount"], 1);
    assert_eq!(result["omittedImageReferenceIds"], json!([]));
    let zip_bytes = fs::read(dir.path().join("reading.zip")).unwrap();
    assert!(export("reading.zip", selected.clone())
        .unwrap_err()
        .starts_with("BOARD_EXPORT_PATH:"));
    assert_eq!(fs::read(dir.path().join("reading.zip")).unwrap(), zip_bytes);
    let mut archive = zip::ZipArchive::new(Cursor::new(zip_bytes)).unwrap();
    assert_eq!(archive.len(), 3);
    let extracted = dir.path().join("offline");
    archive.extract(&extracted).unwrap();
    let md = fs::read_to_string(extracted.join("README.md")).unwrap();
    assert!(md.contains("所属分组：卡片 1"));
    assert!(md.contains("卡片 2 → 卡片 3 · 支持 · 实地记录"));
    assert!(md.contains("[来源清单](sources.json)"));
    assert!(md.contains("![引用原图](assets/image-0001.png)"));
    assert!(md.contains("> 第一行  \n> \\<script\\>"));
    assert!(!md.contains("<script>"));
    assert!(!md.contains("](https://"));
    let manifest: Value =
        serde_json::from_slice(&fs::read(extracted.join("sources.json")).unwrap()).unwrap();
    let asset = &manifest["images"][reference_id];
    let path = asset["path"].as_str().unwrap();
    assert_eq!(path, "assets/image-0001.png");
    assert_eq!(asset["bytes"], original.len());
    assert_eq!(asset["sha256"], format!("{:x}", Sha256::digest(&original)));
    assert_eq!(fs::read(extracted.join(path)).unwrap(), original);
    assert!(!manifest.to_string().contains(&file.id));

    assert_eq!(export("text-only.zip", json!([])).unwrap()["imageCount"], 0);
    let archive =
        zip::ZipArchive::new(fs::File::open(dir.path().join("text-only.zip")).unwrap()).unwrap();
    assert_eq!(archive.len(), 2);
    assert!(export("bad-selection.zip", json!(["outside-board"])).is_err());
    assert!(!dir.path().join("bad-selection.zip").exists());

    let request = make_request("changed-mid-export.zip", selected.clone());
    let planned = store.board_export_snapshot(&request.board).unwrap();
    fs::write(&file.path, "changed since snapshot").unwrap();
    assert!(planned
        .write_zip(request)
        .unwrap_err()
        .starts_with("FILE_CHANGED:"));
    assert!(!dir.path().join("changed-mid-export.zip").exists());
    let omitted = export("stale.zip", selected).unwrap();
    assert_eq!(omitted["imageCount"], 0);
    assert_eq!(omitted["omittedImageReferenceIds"], json!([reference_id]));
    let mut archive =
        zip::ZipArchive::new(fs::File::open(dir.path().join("stale.zip")).unwrap()).unwrap();
    let md = std::io::read_to_string(archive.by_name("README.md").unwrap()).unwrap();
    assert!(md.contains("来源待核对"));
    assert!(!md.contains("](assets/"));
    assert_eq!(get(&store, &saved), saved);
}

#[test]
fn board_export_selected_cards_preserve_only_their_relationships_and_sources() {
    use std::fs;

    let (dir, mut store, project, board) = fixture();
    let included = image_ref(&mut store, &dir, &project);
    let project = store
        .projects_read("projects.get", &json!({"id":project["id"]}))
        .unwrap()["project"]
        .clone();
    let excluded = image_ref(&mut store, &dir, &project);
    let excluded_file = store
        .file_metadata(excluded["fileId"].as_str().unwrap())
        .unwrap();
    let mut group = node("private-group");
    group["content"] = json!({"kind":"group","title":"私有分组"});
    let mut visible = node("card");
    visible["parentId"] = json!("private-group");
    visible["content"]["text"] = json!("可分享文字");
    let mut private = node("private-card");
    private["content"]["text"] = json!("私有文字");
    let mut shared_ref = node("ref");
    shared_ref["content"] = json!({"kind":"reference","referenceId":included["id"]});
    let mut private_ref = node("private-ref");
    private_ref["content"] = json!({"kind":"reference","referenceId":excluded["id"]});
    let saved = apply(&mut store, &board, json!([
        put(group), put(visible), put(private), put(shared_ref), put(private_ref),
        {"op":"putEdge","expectedVersion":0,"edge":{"id":"inside","version":1,"source":"card","target":"ref","relation":"supports","label":"保留关系"}},
        {"op":"putEdge","expectedVersion":0,"edge":{"id":"outside","version":1,"source":"card","target":"private-ref","relation":"related","label":"私有关系"}}
    ])).unwrap();
    let scope = |node_ids| {
        json!({
            "boardId":saved["id"], "expectedVersion":saved["version"],
            "scope":{"kind":"cards","nodeIds":node_ids},
        })
    };
    let selection = scope(json!(["ref", "card"]));
    let preview = store
        .boards_read("boards.exportPreview", &selection)
        .unwrap();
    assert_eq!(preview["board"]["nodes"].as_object().unwrap().len(), 2);
    assert!(preview["board"]["nodes"]["card"]["parentId"].is_null());
    assert_eq!(preview["board"]["edges"].as_object().unwrap().len(), 1);
    assert_eq!(
        preview["board"]["edges"]["inside"],
        saved["edges"]["inside"]
    );
    assert_eq!(
        preview["manifest"]["selectedNodeIds"],
        json!(["card", "ref"])
    );
    let sources = preview["manifest"]["sources"].as_object().unwrap();
    assert_eq!(sources.len(), 1);
    assert!(sources.contains_key(included["id"].as_str().unwrap()));

    let grouped = store
        .boards_read(
            "boards.exportPreview",
            &scope(json!(["private-group", "card"])),
        )
        .unwrap();
    assert_eq!(
        grouped["board"]["nodes"]["card"]["parentId"],
        "private-group"
    );
    assert_eq!(grouped["manifest"]["sources"], json!({}));

    let path = dir.path().join("selected.zip");
    let export = |id| {
        let request = crate::board_export::WriteRequest::parse(&json!({
            "board":selection, "path":path, "imageReferenceIds":[id],
        }))?;
        store
            .board_export_snapshot(&request.board)?
            .write_zip(request)
    };
    assert!(export(&excluded["id"])
        .unwrap_err()
        .starts_with("INVALID_INPUT:"));
    assert!(!path.exists());
    assert_eq!(export(&included["id"]).unwrap()["imageCount"], 1);
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    assert_eq!(zip.len(), 3);
    let md = std::io::read_to_string(zip.by_name("README.md").unwrap()).unwrap();
    assert!(md.contains("导出范围：选定卡片"));
    assert!(md.contains("可分享文字"));
    assert!(md.contains("保留关系"));
    assert!(!md.contains("私有"));
    assert!(!md.contains(&excluded_file.name));
    let manifest: Value = serde_json::from_reader(zip.by_name("sources.json").unwrap()).unwrap();
    assert_eq!(manifest["sources"], preview["manifest"]["sources"]);
    assert_eq!(
        manifest["selectedNodeIds"],
        preview["manifest"]["selectedNodeIds"]
    );
    assert!(manifest["images"]
        .get(excluded["id"].as_str().unwrap())
        .is_none());
    assert_eq!(get(&store, &saved), saved);
}

#[test]
fn board_export_invalid_selection_never_falls_back_to_full_board() {
    let (_dir, mut store, _project, board) = fixture();
    let saved = apply(&mut store, &board, json!([put(node("a"))])).unwrap();
    let preview = |version, scope| {
        store.boards_read(
            "boards.exportPreview",
            &json!({
                "boardId":saved["id"], "expectedVersion":version, "scope":scope,
            }),
        )
    };
    for scope in [
        Value::Null,
        json!({"kind":"cards"}),
        json!({"kind":"cards","nodeIds":[]}),
        json!({"kind":"cards","nodeIds":["a","a"]}),
        json!({"kind":"cards","nodeIds":["missing"]}),
        json!({"kind":"cards","nodeIds":vec!["a"; crate::boards::MAX_NODES + 1]}),
        json!({"kind":"wholeBoard","nodeIds":["a"]}),
    ] {
        assert!(preview(&saved["version"], scope)
            .unwrap_err()
            .starts_with("INVALID_INPUT:"));
    }
    assert!(
        preview(&board["version"], json!({"kind":"cards","nodeIds":["a"]}))
            .unwrap_err()
            .starts_with("BOARD_CONFLICT:")
    );
    assert_eq!(
        preview(&saved["version"], json!({"kind":"wholeBoard"})).unwrap()["board"],
        saved
    );
}

#[test]
fn board_export_publication_adds_offline_html_and_keeps_user_text_literal() {
    let (dir, mut store, project, board) = fixture();
    let reference = image_ref(&mut store, &dir, &project);
    let file = store
        .file_metadata(reference["fileId"].as_str().unwrap())
        .unwrap();
    let mut card = node("a");
    card["content"] = json!({"kind":"reference","referenceId":reference["id"]});
    let mut second = card.clone();
    second["id"] = json!("b");
    let mut excluded = node("c");
    excluded["content"]["text"] = json!("私有文字");
    let saved = apply(&mut store, &board, json!([
        {"op":"rename","title":"西入口 & <复核>"}, put(card), put(second), put(excluded),
        {"op":"putEdge","expectedVersion":0,"edge":{"id":"e","version":1,"source":"a","target":"b","relation":"supports","label":"关系 <b>"}}
    ])).unwrap();
    let publication = json!({"author":"  周 & 梁  ","license":"获准引用\n<script>文本</script>"});
    let request = |publication| {
        json!({
            "boardId":saved["id"], "expectedVersion":saved["version"],
            "scope":{"kind":"cards","nodeIds":["a","b"]}, "publication":publication,
        })
    };
    for invalid in [
        json!({"author":"双\n行"}),
        json!({"author":"甲".repeat(121)}),
        json!({"license":"条".repeat(2001)}),
        json!({"license":"\u{0000}"}),
        json!({"sourceUrl":"https://example.invalid"}),
    ] {
        assert!(store
            .boards_read("boards.exportPreview", &request(invalid))
            .unwrap_err()
            .starts_with("INVALID_INPUT:"));
    }
    let preview = store
        .boards_read("boards.exportPreview", &request(publication.clone()))
        .unwrap();
    let metadata = json!({"author":"周 & 梁","license":"获准引用\n<script>文本</script>"});
    assert_eq!(preview["manifest"]["publication"], metadata);
    assert_eq!(preview["manifest"]["htmlDocument"], "index.html");
    let path = dir.path().join("publication.zip");
    let output = crate::board_export::WriteRequest::parse(&json!({
        "board": request(publication), "path":path, "imageReferenceIds":[reference["id"]],
    }))
    .unwrap();
    store
        .board_export_snapshot(&output.board)
        .unwrap()
        .write_zip(output)
        .unwrap();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    assert_eq!(zip.len(), 4);
    let html = std::io::read_to_string(zip.by_name("index.html").unwrap()).unwrap();
    assert!(html.contains("西入口 &amp; &lt;复核&gt;"));
    assert!(html.contains("署名 · 周 &amp; 梁"));
    assert!(html.contains("&lt;script&gt;文本&lt;/script&gt;"));
    assert!(html.contains("src=\"assets/image-0001.png\""));
    assert_eq!(html.matches("href=\"#source-1\"").count(), 2);
    assert!(html.contains("返回卡片 <a href=\"#card-1\">卡片 1</a> <a href=\"#card-2\">卡片 2</a>"));
    assert!(html.contains("关系 &lt;b&gt;"));
    for excluded in ["<script>", "私有文字", &file.path] {
        assert!(!html.contains(excluded));
    }
    let md = std::io::read_to_string(zip.by_name("README.md").unwrap()).unwrap();
    assert!(md.contains("[打开离线阅读页](index.html)"));
    assert!(md.contains("署名 · 周 \\& 梁"));
    let manifest: Value = serde_json::from_reader(zip.by_name("sources.json").unwrap()).unwrap();
    assert_eq!(manifest["publication"], metadata);
    assert_eq!(manifest["htmlDocument"], "index.html");
    assert_eq!(get(&store, &saved), saved);
}

#[test]
fn references_require_same_project_active_identity_and_keep_deleted_placeholders() {
    let (d, mut s, p, b) = fixture();
    let r = image_ref(&mut s, &d, &p);
    let mut n = node("r");
    n["content"] = json!({"kind":"reference","referenceId":r["id"]});
    let p2 = s
        .projects_mutate("projects.create", &json!({"name":"另一个项目"}))
        .unwrap()["project"]
        .clone();
    let b2 = s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":p2["id"],"title":"其他板"}),
        )
        .unwrap()["board"]
        .clone();
    assert!(apply(&mut s, &b2, json!([put(n.clone())]))
        .unwrap_err()
        .starts_with("BOARD_SCOPE"));
    let next = apply(&mut s, &b, json!([put(n.clone())])).unwrap();
    s.conn
        .execute(
            "UPDATE evidence_refs SET state='deleted' WHERE id=?",
            [r["id"].as_str().unwrap()],
        )
        .unwrap();
    let mut moved = next["nodes"]["r"].clone();
    moved["version"] = json!(2);
    moved["x"] = json!(20);
    assert!(apply(
        &mut s,
        &next,
        json!([{"op":"putNode","expectedVersion":1,"node":moved}])
    )
    .is_ok());
    n["id"] = json!("new");
    let current = get(&s, &b);
    assert!(apply(&mut s, &current, json!([put(n)]))
        .unwrap_err()
        .starts_with("BOARD_SCOPE"));
    s.validate().unwrap();
}
#[test]
fn v10_migration_protects_old_library_and_failure_is_atomic() {
    let (d, s, p, _b) = fixture();
    to_v10(&s);
    drop(s);
    let root = d.path().join("library");
    let s = Store::open(&root).unwrap();
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        crate::db::CURRENT_SCHEMA_VERSION
    );
    let copies: Vec<_> = std::fs::read_dir(root.join("backups"))
        .unwrap()
        .flatten()
        .filter(|x| {
            x.file_name()
                .to_string_lossy()
                .starts_with("before-boards-schema-v10-")
        })
        .collect();
    assert!(copies.len() >= 2);
    let saved = copies
        .iter()
        .map(|entry| Connection::open(entry.path()).unwrap())
        .find(|c| {
            c.query_row(
                "SELECT count(*) FROM projects WHERE id=?",
                [p["id"].as_str().unwrap()],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
                == 1
        })
        .expect("upgrade protection copy must contain the existing project");
    assert_eq!(
        saved
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        10
    );
    crate::db::validate_database(&saved).unwrap();
    assert_eq!(
        saved
            .query_row(
                "SELECT name FROM projects WHERE id=?",
                [p["id"].as_str().unwrap()],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
        "研究"
    );
    to_v10(&s);
    s.conn.execute_batch("CREATE TEMP TRIGGER fail_schema BEFORE INSERT ON schema_migrations WHEN NEW.version=11 BEGIN SELECT RAISE(ABORT,'migration failure');END;").unwrap();
    assert!(boards_store::migrate(&s.conn).is_err());
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        10
    );
    assert_eq!(
        s.conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='boards'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
#[test]
fn old_backup_migrates_and_forged_schema_or_cross_project_references_are_rejected() {
    let (d, mut s, p, b) = fixture();
    to_v10(&s);
    let old = d.path().join("old.sqtagbackup");
    s.export_backup(&old).unwrap();
    boards_store::migrate(&s.conn).unwrap();
    s.restore_backup(&old).unwrap();
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        crate::db::CURRENT_SCHEMA_VERSION
    );
    let r = image_ref(&mut s, &d, &p);
    let other = s
        .projects_mutate("projects.create", &json!({"name":"other"}))
        .unwrap()["project"]
        .clone();
    let board = s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":other["id"],"title":"fake"}),
        )
        .unwrap()["board"]
        .clone();
    let mut n = node("forged");
    n["content"] = json!({"kind":"reference","referenceId":r["id"]});
    s.conn
        .execute(
            "INSERT INTO board_nodes VALUES(?,?,1,?)",
            params![board["id"].as_str().unwrap(), "forged", n.to_string()],
        )
        .unwrap();
    assert!(s.validate().is_err());
    s.conn.execute("DELETE FROM board_nodes", []).unwrap();
    s.conn.pragma_update(None, "user_version", 10).unwrap();
    assert!(s.validate().is_err());
    s.conn.pragma_update(None, "user_version", 11).unwrap();
    s.conn.execute_batch("DROP INDEX boards_project").unwrap();
    assert!(s.validate().is_err());
    assert!(s
        .export_backup(&d.path().join("forged.sqtagbackup"))
        .is_err());
    let _ = b;
}
#[test]
fn project_export_cannot_silently_discard_saved_boards_and_requests_are_strict() {
    let (d, mut s, p, _b) = fixture();
    let r = image_ref(&mut s, &d, &p);
    assert!(s
        .transfer_plan(&json!({"ids":[r["fileId"]]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_BOARD_UNSUPPORTED"));
    s.conn
        .execute(
            "DELETE FROM project_files WHERE project_id=?",
            [p["id"].as_str().unwrap()],
        )
        .unwrap();
    assert!(s
        .transfer_plan(&json!({"ids":[r["fileId"]]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_BOARD_UNSUPPORTED"));
    assert!(s
        .boards_mutate(
            "boards.create",
            &json!({"projectId":p["id"],"title":"bad","path":"arbitrary"})
        )
        .is_err());
    assert!(s
        .boards_read("boards.list", &json!({"projectId":p["id"],"limit":0}))
        .is_err());
    assert_eq!(
        s.boards_read("boards.list", &json!({"projectId":p["id"]}))
            .unwrap()["total"],
        1
    );
}

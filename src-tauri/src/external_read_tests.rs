use super::*;
use std::{fs, path::Path};

struct Fixture {
    tmp: tempfile::TempDir,
    store: Store,
    library: String,
    project: String,
    other: String,
    file: String,
    private_file: String,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open(&tmp.path().join("library")).unwrap();
        let library = store
            .conn
            .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                r.get(0)
            })
            .unwrap();
        let project = make_project(&mut store, "可读项目");
        let other = make_project(&mut store, "独立项目");
        let file = add_image(&mut store, &tmp.path().join("02-日照.png"));
        let private_file = add_image(&mut store, &tmp.path().join("01-日照.png"));
        put_member(&mut store, &project, &file);
        put_member(&mut store, &other, &private_file);
        Self {
            tmp,
            store,
            library,
            project,
            other,
            file,
            private_file,
        }
    }

    fn call(&self, tool: &str, args: Value) -> Result<Value> {
        let request = serde_json::to_vec(&json!({"tool":tool,"arguments":args})).unwrap();
        let bytes = self.store.external_read(
            &ProjectGrant {
                project_id: &self.project,
                library_id: &self.library,
            },
            &request,
        )?;
        Ok(serde_json::from_slice(&bytes).unwrap())
    }
}

fn make_project(store: &mut Store, name: &str) -> String {
    store
        .projects_mutate(
            "projects.create",
            &json!({"name":name,"goal":"核对入口日照"}),
        )
        .unwrap()["project"]["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn add_image(store: &mut Store, path: &Path) -> String {
    image::RgbImage::new(12, 8).save(path).unwrap();
    store
        .add_file_with_ai(&crate::fsops::inspect(path).unwrap(), false)
        .unwrap();
    store
        .conn
        .query_row(
            "SELECT id FROM files WHERE name=?",
            [path.file_name().unwrap().to_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap()
}

fn put_member(store: &mut Store, project: &str, file: &str) {
    let version = projects::project(&store.conn, project).unwrap()["version"].clone();
    store.projects_mutate("projects.members.put",&json!({"projectId":project,"fileId":file,"expectedVersion":version,"expectedMemberVersion":0,"intent":"复核依据","state":"reference"})).unwrap();
}

fn add_reference(store: &mut Store, project: &str, file: &str) -> String {
    let source = store.file_metadata(file).unwrap();
    store.evidence_mutate("evidence.create",&json!({
        "projectId":project, "note":"不随响应返回的原注",
        "body":{"kind":"image","source":{"fileId":file,"revision":source.revision,"identity":source.identity},
            "rect":{"x":0.1,"y":0.2,"width":0.3,"height":0.4}}
    })).unwrap()["ref"]["id"].as_str().unwrap().to_owned()
}

fn rejects(result: Result<impl std::fmt::Debug>, code: &str) {
    let error = result.unwrap_err();
    assert!(error.starts_with(&format!("{code}:")), "{error}");
}

#[test]
fn search_applies_membership_before_count_and_pagination() {
    let f = Fixture::new();
    let result = f
        .call(
            "search_library",
            json!({"projectId":f.project,"text":"日照","limit":1,"maxBytes":4096}),
        )
        .unwrap();
    assert_eq!(result["files"][0]["fileId"], f.file);
    assert_eq!(result["total"], 1);
    assert_eq!(result["hasMore"], false);
    let next = f
        .call(
            "search_library",
            json!({"projectId":f.project,"text":"日照","limit":1,"offset":1,"maxBytes":4096}),
        )
        .unwrap();
    assert_eq!(next["files"], json!([]));
    let full = f
        .store
        .query(&Query {
            text: "日照".into(),
            limit: 10,
            ..Query::default()
        })
        .unwrap();
    assert_eq!(full["total"], 2);
}

#[test]
fn grant_binds_project_and_library_and_rejects_absent_members() {
    let f = Fixture::new();
    rejects(
        f.call(
            "search_library",
            json!({"projectId":f.other,"text":"","limit":1,"maxBytes":4096}),
        ),
        "MCP_SCOPE_DENIED",
    );
    let args = json!({"projectId":f.project,"fileId":f.private_file,"maxBytes":4096});
    let unknown = json!({"projectId":f.project,"fileId":"unknown","maxBytes":4096});
    assert_eq!(
        f.call("get_file_summary", args).unwrap_err(),
        f.call("get_file_summary", unknown).unwrap_err()
    );
    let request = serde_json::to_vec(&json!({"tool":"get_project_context","arguments":{"projectId":f.project,"limit":1,"maxBytes":4096}})).unwrap();
    rejects(
        f.store.external_read(
            &ProjectGrant {
                library_id: "different-library",
                project_id: &f.project,
            },
            &request,
        ),
        "MCP_SCOPE_DENIED",
    );
}

#[test]
fn evidence_has_stable_project_scoped_locator_and_reports_source_changes() {
    let mut f = Fixture::new();
    let reference = add_reference(&mut f.store, &f.project, &f.file);
    let not_shared = add_reference(&mut f.store, &f.other, &f.private_file);
    let read_args = || json!({"projectId":f.project,"referenceId":reference,"maxBytes":4096});
    let result = f.call("get_evidence_ref", read_args()).unwrap();
    assert_eq!(result["fileId"], f.file);
    assert_eq!(result["referenceId"], reference);
    assert_eq!(
        result["locator"],
        json!({"kind":"image","rect":{"x":0.1,"y":0.2,"width":0.3,"height":0.4}})
    );
    assert_eq!(result["validity"], "current");
    rejects(
        f.call(
            "get_evidence_ref",
            json!({"projectId":f.project,"referenceId":not_shared,"maxBytes":4096}),
        ),
        "MCP_NOT_FOUND",
    );
    let context = f
        .call(
            "get_project_context",
            json!({"projectId":f.project,"limit":1,"maxBytes":4096}),
        )
        .unwrap();
    assert_eq!(
        context["references"],
        json!([{"referenceId":reference,"fileId":f.file,"version":1}])
    );
    assert!(!context["hasMore"].as_bool().unwrap());
    let path = f.tmp.path().join("02-日照.png");
    fs::rename(&path, f.tmp.path().join("renamed.png")).unwrap();
    assert_ne!(
        f.call("get_evidence_ref", read_args()).unwrap()["validity"],
        "current"
    );
    let version = projects::project(&f.store.conn, &f.project).unwrap()["version"].clone();
    f.store.projects_mutate("projects.members.remove",&json!({"projectId":f.project,"fileId":f.file,"expectedVersion":version,"expectedMemberVersion":1})).unwrap();
    rejects(f.call("get_evidence_ref", read_args()), "MCP_NOT_FOUND");
    let context = f
        .call(
            "get_project_context",
            json!({"projectId":f.project,"limit":1,"maxBytes":4096}),
        )
        .unwrap();
    assert_eq!(context["references"], json!([]));
}

#[test]
fn projected_responses_omit_internal_fields_and_do_not_write() {
    let mut f = Fixture::new();
    let reference = add_reference(&mut f.store, &f.project, &f.file);
    let changes = f.store.conn.total_changes();
    let result = f
        .call(
            "get_file_summary",
            json!({"projectId":f.project,"fileId":f.file,"maxBytes":4096}),
        )
        .unwrap();
    let file = result["file"].as_object().unwrap();
    assert_eq!(file.len(), 6);
    assert!(["fileId", "name", "kind", "status", "bytes", "version"]
        .iter()
        .all(|key| file.contains_key(*key)));
    let evidence = f
        .call(
            "get_evidence_ref",
            json!({"projectId":f.project,"referenceId":reference,"maxBytes":4096}),
        )
        .unwrap();
    assert_eq!(evidence.as_object().unwrap().len(), 6);
    for key in [
        "path",
        "parent",
        "identity",
        "source",
        "note",
        "webSource",
        "error",
    ] {
        assert!(evidence.get(key).is_none());
        assert!(evidence["locator"].get(key).is_none());
    }
    assert_eq!(f.store.conn.total_changes(), changes);
}

#[test]
fn text_citations_keep_scalar_range_quote_and_location() {
    let mut f = Fixture::new();
    f.store.search_control("enable").unwrap();
    let path = f.tmp.path().join("quote.txt");
    fs::write(&path, "前😀精确摘录\n独立证据").unwrap();
    f.store
        .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
        .unwrap();
    while let Some(work) = f.store.search_next().unwrap() {
        f.store
            .search_commit(&work, crate::search::read(&work))
            .unwrap();
    }
    let file_id: String = f
        .store
        .conn
        .query_row("SELECT id FROM files WHERE name='quote.txt'", [], |r| {
            r.get(0)
        })
        .unwrap();
    put_member(&mut f.store, &f.project, &file_id);
    let file = f.store.file_metadata(&file_id).unwrap();
    let anchor = f
        .store
        .anchor_document(&file)
        .unwrap()
        .anchor(crate::anchors::Range { start: 1, end: 6 }, None)
        .unwrap();
    let reference = f
        .store
        .evidence_mutate(
            "evidence.create",
            &json!({
                "projectId":f.project,"body":Body::Text { anchor },"note":"不随响应返回"
            }),
        )
        .unwrap()["ref"]["id"]
        .clone();
    let reply = f
        .call(
            "get_evidence_ref",
            json!({"projectId":f.project,"referenceId":reference,"maxBytes":4096}),
        )
        .unwrap();
    assert_eq!(reply["validity"], "current");
    assert_eq!(
        reply["locator"],
        json!({
            "kind":"text","target":{"kind":"text"},"range":{"start":1,"end":6},"quote":"😀精确摘录"
        })
    );
}

#[test]
fn invalid_inputs_and_small_payload_budgets_are_rejected() {
    let f = Fixture::new();
    rejects(
        f.call(
            "get_file_summary",
            json!({"projectId":f.project,"fileId":f.file,"maxBytes":4096,"includePath":true}),
        ),
        "MCP_INVALID_INPUT",
    );
    rejects(
        f.call(
            "delete_file",
            json!({"projectId":f.project,"fileId":f.file,"maxBytes":4096}),
        ),
        "MCP_INVALID_INPUT",
    );
    for (limit, offset) in [(0, 0), (51, 0), (1, 10_001)] {
        rejects(f.call("search_library",json!({"projectId":f.project,"text":"","limit":limit,"offset":offset,"maxBytes":4096})), "MCP_INVALID_INPUT");
    }
    for max_bytes in [0, 127, 65_537] {
        rejects(
            f.call(
                "get_project_context",
                json!({"projectId":f.project,"limit":1,"maxBytes":max_bytes}),
            ),
            "MCP_INVALID_INPUT",
        );
    }
    rejects(
        f.call(
            "get_project_context",
            json!({"projectId":f.project,"limit":1,"maxBytes":128}),
        ),
        "MCP_RESPONSE_LIMIT",
    );
    rejects(
        f.call(
            "search_library",
            json!({"projectId":f.project,"text":"a".repeat(8192),"limit":1,"maxBytes":4096}),
        ),
        "MCP_INVALID_INPUT",
    );
}

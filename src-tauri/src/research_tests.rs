use super::*;
use crate::{anchors::Range, fsops};

#[test]
fn exact_quotes_without_offsets_resolve_only_when_the_position_is_unique() {
    assert_eq!(
        resolve_relative_quote("前😀入口雨棚。", "入口雨棚。", None).unwrap(),
        Range { start: 2, end: 7 },
    );
    assert!(resolve_relative_quote("雨雨雨", "雨雨", None)
        .unwrap_err()
        .starts_with("RESEARCH_CITATION_AMBIGUOUS:"));
    assert!(resolve_relative_quote("入口雨棚。", "入口雨棚!", None)
        .unwrap_err()
        .starts_with("RESEARCH_CITATION_MISMATCH:"));
    assert!(
        resolve_relative_quote("前😀入口", "入口", Some(Range { start: 0, end: 2 }))
            .unwrap_err()
            .starts_with("RESEARCH_CITATION_MISMATCH:")
    );
}

#[test]
fn task_modes_scope_cases_validate_cells_and_keep_both_sides_of_counterevidence() {
    let dir = fsops::TmpDir::new();
    let mut store = Store::open(&dir.path().join("library")).unwrap();
    store.search_control("enable").unwrap();
    let project = store
        .projects_mutate("projects.create", &json!({"name":"案例"}))
        .unwrap();
    let project_id = &project["project"]["id"];
    let mut ids = Vec::new();
    for (index, (name, quote)) in [
        ("north.txt", "入口有雨棚"),
        ("south.txt", "入口无雨棚"),
        ("other.txt", "入口设等候区"),
    ]
    .into_iter()
    .enumerate()
    {
        let path = dir.path().join(name);
        std::fs::write(&path, quote).unwrap();
        store
            .add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
            .unwrap();
        while let Some(work) = store.search_next().unwrap() {
            store
                .search_commit(&work, crate::search::read(&work))
                .unwrap();
        }
        let id: String = store
            .conn
            .query_row("SELECT id FROM files WHERE name=?", [name], |r| r.get(0))
            .unwrap();
        store.projects_mutate("projects.members.put", &json!({
            "projectId":project_id,"fileId":id,"expectedVersion":index+1,"expectedMemberVersion":0,
            "intent":"","state":"reference",
        })).unwrap();
        let file = store.file_metadata(&id).unwrap();
        let anchor = store
            .anchor_document(&file)
            .unwrap()
            .anchor(
                Range {
                    start: 0,
                    end: quote.chars().count(),
                },
                None,
            )
            .unwrap();
        store
            .evidence_mutate(
                "evidence.create",
                &json!({
                    "projectId":project_id,"body":Body::Text {anchor},"note":"",
                }),
            )
            .unwrap();
        ids.push(id);
    }
    store
        .save_ai_settings(&json!({
            "config":{"endpoint":"http://127.0.0.1:12345/v1","model":"task-test"}
        }))
        .unwrap();
    let search = |task| json!({"projectId":project_id,"question":"入口都有雨棚","keywords":"入口","task":task});
    let compare = search(json!({"kind":"compare","fileIds":[ids[0],ids[1]]}));
    let preview = store.research_search(&compare).unwrap();
    assert_eq!(preview["matchedCount"], 2);
    assert_eq!(
        preview["inputBytes"],
        preview["modelInput"].to_string().len()
    );
    assert!(!preview["modelInput"].to_string().contains("north.txt"));
    let evidence = preview["modelInput"]["evidence"].as_array().unwrap();
    let north = evidence.iter().find(|item| item["caseId"] == "C1").unwrap();
    let south = evidence.iter().find(|item| item["caseId"] == "C2").unwrap();
    assert_eq!(north["quote"], "入口有雨棚");
    assert_eq!(south["quote"], "入口无雨棚");
    let reordered = search(json!({"kind":"compare","fileIds":[ids[1],ids[0]]}));
    assert_ne!(
        store.research_search(&reordered).unwrap()["inputHash"],
        preview["inputHash"]
    );
    let outside = search(json!({"kind":"compare","fileIds":[ids[0],"outside"]}));
    assert!(store
        .research_search(&outside)
        .unwrap_err()
        .starts_with("RESEARCH_EVIDENCE_SCOPE:"));
    let prepare = |search: &Value, preview: &Value| {
        store
            .prepare_research_run(&json!({
                "search":search,"confirmSend":true,"expectedInputHash":preview["inputHash"],
                "expectedEndpoint":"http://127.0.0.1:12345/v1","expectedModel":"task-test",
            }))
            .unwrap()
            .unwrap()
    };
    let response = |answer: &Value| {
        json!({"choices":[{"finish_reason":"stop",
        "message":{"role":"assistant","content":answer.to_string()}}]})
    };
    let citation = |item: &Value| {
        json!({"citationId":item["citationId"],"quote":item["quote"],
        "range":{"start":0,"end":5}})
    };
    let mut answer = json!({"claims":[],"unknowns":[],"citations":[citation(north)],
        "cells":[{"caseId":"C1","dimension":"shelter","text":"有雨棚","citationIds":[north["citationId"]]}]});
    let result = prepare(&compare, &preview)
        .finish(&store, &response(&answer))
        .unwrap();
    let displayed = result.preview().unwrap();
    assert_eq!(displayed["caseLabels"], json!(["north.txt", "south.txt"]));
    assert_eq!(
        displayed["comparison"][0]["cells"][1]["value"]["text"],
        "有雨棚"
    );
    assert!(displayed["comparison"][1]["cells"][1]["value"].is_null());
    let missing = json!({"claims":[],"unknowns":[],"citations":[citation(south)],
        "cells":[{"caseId":"C2","dimension":"materials","text":" UNKNOWN. ","citationIds":[south["citationId"]]}]});
    let missing = prepare(&compare, &preview)
        .finish(&store, &response(&missing))
        .unwrap()
        .preview()
        .unwrap();
    assert_eq!(missing["status"], "insufficientEvidence");
    assert!(missing["comparison"][1]["cells"][2]["value"].is_null());
    assert_eq!(missing["citations"][0]["quote"], "入口无雨棚");
    let negative = json!({"claims":[],"unknowns":[],"citations":[citation(south)],
        "cells":[{"caseId":"C2","dimension":"shelter","text":"无雨棚","citationIds":[south["citationId"]]}]});
    let negative = prepare(&compare, &preview)
        .finish(&store, &response(&negative))
        .unwrap()
        .preview()
        .unwrap();
    assert_eq!(
        negative["comparison"][1]["cells"][1]["value"]["text"],
        "无雨棚"
    );
    store.save_research_run("case-test", &result).unwrap();
    assert_eq!(
        store.research_run_get("case-test").unwrap()["comparison"],
        displayed["comparison"]
    );
    store.validate().unwrap();
    answer["cells"][0]["caseId"] = json!("C2");
    assert!(prepare(&compare, &preview)
        .finish(&store, &response(&answer))
        .is_err());
    answer["cells"][0]["caseId"] = json!("C1");
    answer["cells"][0]["dimension"] = json!("invented");
    assert!(prepare(&compare, &preview)
        .finish(&store, &response(&answer))
        .is_err());

    let counter = search(json!({"kind":"counterEvidence"}));
    let preview = store.research_search(&counter).unwrap();
    let excerpts = preview["modelInput"]["evidence"].as_array().unwrap();
    let north = excerpts
        .iter()
        .find(|item| item["quote"] == "入口有雨棚")
        .unwrap();
    let south = excerpts
        .iter()
        .find(|item| item["quote"] == "入口无雨棚")
        .unwrap();
    let mut answer = json!({"claims":[
        {"text":"北侧有雨棚","stance":"support","citationIds":[north["citationId"]]},
        {"text":"南侧无雨棚","stance":"counter","citationIds":[south["citationId"]]},
    ],"citations":[citation(north),citation(south)],"unknowns":[]});
    let result = prepare(&counter, &preview)
        .finish(&store, &response(&answer))
        .unwrap()
        .preview()
        .unwrap();
    assert_eq!(result["claims"][0]["stance"], "support");
    assert_eq!(result["claims"][1]["stance"], "counter");
    answer["claims"][1]["stance"] = Value::Null;
    assert!(prepare(&counter, &preview)
        .finish(&store, &response(&answer))
        .is_err());
}

#[test]
fn research_uses_only_selected_current_project_excerpts_and_checks_exact_citations() {
    let dir = fsops::TmpDir::new();
    let mut store = Store::open(&dir.path().join("library")).unwrap();
    store.search_control("enable").unwrap();
    let path = dir.path().join("入口.txt");
    let prefix = "前😀入口雨棚\n独立段落\n";
    std::fs::write(&path, format!("{prefix}{}", "证".repeat(3000))).unwrap();
    store
        .add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    while let Some(work) = store.search_next().unwrap() {
        store
            .search_commit(&work, crate::search::read(&work))
            .unwrap();
    }
    let file_id: String = store
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    let project = store
        .projects_mutate("projects.create", &json!({"name":"入口研究"}))
        .unwrap();
    let project_id = project["project"]["id"].as_str().unwrap();
    let other = store
        .projects_mutate("projects.create", &json!({"name":"另一项目"}))
        .unwrap();
    let other_id = other["project"]["id"].as_str().unwrap();
    for id in [project_id, other_id] {
        store
            .projects_mutate(
                "projects.members.put",
                &json!({
                    "projectId":id,"fileId":file_id,"expectedVersion":1,"expectedMemberVersion":0,
                    "intent":"","state":"reference"
                }),
            )
            .unwrap();
    }
    let file = store.file_metadata(&file_id).unwrap();
    let anchor = store
        .anchor_document(&file)
        .unwrap()
        .anchor(Range { start: 1, end: 6 }, None)
        .unwrap();
    let create =
        |store: &mut Store, id: &str| {
            store.evidence_mutate("evidence.create", &json!({
            "projectId":id,"body":Body::Text { anchor: anchor.clone() },"note":"私有笔记"
        })).unwrap()["ref"]["id"].as_str().unwrap().to_owned()
        };
    let reference = create(&mut store, project_id);
    let outside = create(&mut store, other_id);
    let input = |ids: &[&str]| json!({"projectId":project_id,"referenceIds":ids});
    assert_eq!(
        store.research_prepare(&input(&[])).unwrap()["status"],
        "insufficientEvidence"
    );
    assert!(store
        .research_prepare(&input(&[&reference, &outside]))
        .unwrap_err()
        .starts_with("RESEARCH_EVIDENCE_SCOPE:"));
    assert!(store
        .research_prepare(&input(&[&reference, &reference]))
        .unwrap_err()
        .starts_with("INVALID_INPUT:"));
    let preview = store.research_prepare(&input(&[&reference])).unwrap();
    assert_eq!(preview["excerpts"][0]["quote"], "😀入口雨棚");
    assert!(!preview.to_string().contains("私有笔记"));
    let prepared = store
        .prepare_research_evidence(Selection {
            project_id: project_id.to_owned(),
            reference_ids: vec![reference.clone()],
        })
        .unwrap();
    let relative = Range { start: 1, end: 3 };
    assert_eq!(
        prepared
            .verify_citation(&store, "E1", "入口", relative)
            .unwrap(),
        Range { start: 2, end: 4 }
    );
    assert!(prepared
        .verify_citation(&store, "E2", "入口", relative)
        .unwrap_err()
        .starts_with("RESEARCH_CITATION_UNKNOWN:"));
    assert!(prepared
        .verify_citation(&store, "E1", "雨棚", relative)
        .unwrap_err()
        .starts_with("RESEARCH_CITATION_MISMATCH:"));
    assert!(prepared
        .verify_citation(&store, "E1", "入口", Range { start: 1, end: 40 })
        .is_err());
    let other_library = Store::open(&dir.path().join("other-library")).unwrap();
    assert!(prepared
        .verify_citation(&other_library, "E1", "入口", relative)
        .unwrap_err()
        .starts_with("RESEARCH_EVIDENCE_SCOPE:"));

    let start = prefix.chars().count();
    let long = store
        .anchor_document(&file)
        .unwrap()
        .anchor(
            Range {
                start,
                end: start + 3000,
            },
            None,
        )
        .unwrap();
    let long_ids: Vec<_> = (0..2)
        .map(|_| {
            store
                .evidence_mutate(
                    "evidence.create",
                    &json!({
                        "projectId":project_id,"body":Body::Text { anchor: long.clone() }
                    }),
                )
                .unwrap()["ref"]["id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert!(store.research_prepare(&input(&[&long_ids[0]])).is_ok());
    assert!(store
        .research_prepare(&input(&[&long_ids[0], &long_ids[1]]))
        .unwrap_err()
        .starts_with("RESEARCH_EVIDENCE_BUDGET:"));

    let question = format!("{}雨棚情况如何？", "\"\"\\\n".repeat(36));
    let search = |limit| {
        json!({
            "projectId":project_id,"question":question,"keywords":"证 证证 入口","maxInputBytes":limit
        })
    };
    let result = store.research_search(&search(512)).unwrap();
    assert_eq!(result["status"], "ready");
    assert_eq!(result["matchedCount"], 3);
    assert_eq!(result["budgetOmittedCount"], 2);
    let size = result["modelInput"].to_string().len();
    assert!(size > 256);
    assert_eq!(result["inputBytes"], size);
    assert_eq!(
        result["modelInput"]["evidence"],
        json!([{"citationId":"E1","quote":"😀入口雨棚"}])
    );
    assert_eq!(result["excerpts"][0]["referenceId"], reference);
    assert_eq!(
        store.research_search(&search(size)).unwrap(),
        result_with_limit(result, size)
    );
    let too_small = store.research_search(&search(size - 1)).unwrap();
    assert_eq!(too_small["status"], "insufficientEvidence");
    assert!(too_small["modelInput"].is_null());
    let unmatched = store
        .research_search(&json!({"projectId":project_id,"question":"独立段落"}))
        .unwrap();
    assert_eq!(unmatched["matchedCount"], 0);
    assert!(unmatched["modelInput"].is_null());

    let (pending, response, draft) = exercise_research_model(&mut store, search(512));
    let list = json!({"projectId":project_id});
    assert_eq!(store.research_run_list(&list).unwrap()["total"], 0);
    store.save_research_run("run-one", &draft).unwrap();
    store.save_research_run("run-two", &draft).unwrap();
    let before = store.research_run_get("run-one").unwrap();
    assert_eq!(before["sourceStatus"], "current");
    assert!(before["confirmation"].is_null());
    assert_eq!(before["evidence"][0]["quote"], "😀入口雨棚");
    assert!(!before.to_string().contains("research-test-only"));
    let confirm = |id| json!({"id":id,"expectedVersion":1,"conclusion":"  人工判断  "});
    let confirmed = store.research_run_confirm(&confirm("run-one")).unwrap();
    assert_eq!(confirmed["confirmation"]["conclusion"], "人工判断");
    assert!(store
        .research_run_confirm(&confirm("run-one"))
        .unwrap_err()
        .starts_with("VERSION_CONFLICT:"));
    assert_eq!(
        store.research_run_get("run-one").unwrap()["claims"],
        before["claims"]
    );
    assert_eq!(store.research_run_list(&list).unwrap()["total"], 2);
    assert!(store
        .transfer_plan(&json!({"ids":[file_id]}))
        .err()
        .unwrap()
        .starts_with("TRANSFER_RESEARCH_UNSUPPORTED:"));
    store
        .evidence_mutate(
            "evidence.update",
            &json!({
                "id":reference,"expectedVersion":1,"state":"active","note":"已修改的备注"
            }),
        )
        .unwrap();
    assert!(pending
        .finish(&store, &response)
        .err()
        .unwrap()
        .starts_with("RESEARCH_CITATION_STALE:"));
    assert!(prepared
        .verify_citation(&store, "E1", "入口", relative)
        .unwrap_err()
        .starts_with("RESEARCH_CITATION_STALE:"));

    store.projects_mutate("projects.members.remove", &json!({
        "projectId":project_id,"fileId":file_id,"expectedVersion":2,"expectedMemberVersion":1,
    })).unwrap();
    assert!(prepared
        .verify_citation(&store, "E1", "入口", relative)
        .unwrap_err()
        .starts_with("RESEARCH_EVIDENCE_SCOPE:"));
    store.projects_mutate("projects.members.put", &json!({
        "projectId":project_id,"fileId":file_id,"expectedVersion":3,"expectedMemberVersion":0,
        "intent":"","state":"reference"
    })).unwrap();
    std::fs::write(&path, "前😀入口雨棚\n原件已更新").unwrap();
    let stale = store.research_search(&search(512)).unwrap();
    assert_eq!(stale["unavailableCount"], 3);
    assert!(stale["modelInput"].is_null());
    assert!(prepared
        .verify_citation(&store, "E1", "入口", relative)
        .unwrap_err()
        .starts_with("ANCHOR_STALE:"));
    let historical = store.research_run_get("run-one").unwrap();
    assert_eq!(historical["sourceStatus"], "historical");
    assert_eq!(historical["evidence"], before["evidence"]);
    assert_eq!(historical["confirmation"], confirmed["confirmation"]);
    assert!(store
        .research_run_confirm(&confirm("run-two"))
        .unwrap_err()
        .starts_with("RESEARCH_CITATION_STALE:"));
    let backup = dir.path().join("research.sqtagbackup");
    store.export_backup(&backup).unwrap();
    drop(store);
    let store = Store::open(&dir.path().join("library")).unwrap();
    assert_eq!(store.research_run_get("run-one").unwrap(), historical);
    let mut receiver = Store::open(&dir.path().join("receiver")).unwrap();
    receiver.restore_backup(&backup).unwrap();
    assert_eq!(receiver.research_run_get("run-one").unwrap(), historical);
}

#[test]
fn research_history_upgrades_schema_17_with_protection_copy() {
    let dir = fsops::TmpDir::new();
    let root = dir.path().join("library");
    let store = Store::open(&root).unwrap();
    crate::research_runs::drop_schema(&store.conn);
    store.conn.pragma_update(None, "user_version", 17).unwrap();
    store.validate().unwrap();
    drop(store);
    let upgraded = Store::open(&root).unwrap();
    upgraded.validate().unwrap();
    let backup = std::fs::read_dir(root.join("backups"))
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("before-research-runs-schema-v17")
        })
        .unwrap();
    let protected = rusqlite::Connection::open(backup.path()).unwrap();
    assert_eq!(
        protected
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        17
    );
    crate::db::validate_database(&protected).unwrap();
}

fn result_with_limit(mut result: Value, limit: usize) -> Value {
    result["maxInputBytes"] = json!(limit);
    result
}

fn exercise_research_model(
    store: &mut Store,
    search: Value,
) -> (PendingResearch, Value, crate::research_runs::Draft) {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        time::Duration,
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("http://{}/v1", listener.local_addr().unwrap());
    store
        .save_ai_settings(&json!({
            "config":{"endpoint":endpoint,"model":"test-research","enabled":false},
            "apiKey":"research-test-only",
        }))
        .unwrap();
    let preview = store.research_search(&search).unwrap();
    let mut request = json!({
        "search":search,"confirmSend":false,"expectedInputHash":preview["inputHash"],
        "expectedEndpoint":endpoint,"expectedModel":"test-research",
    });
    assert!(store
        .prepare_research_run(&request)
        .err()
        .unwrap()
        .starts_with("RESEARCH_CONSENT_REQUIRED:"));
    request["confirmSend"] = json!(true);
    request["expectedModel"] = json!("other");
    assert!(store
        .prepare_research_run(&request)
        .err()
        .unwrap()
        .starts_with("RESEARCH_MODEL_CHANGED:"));
    request["expectedModel"] = json!("test-research");
    request["expectedInputHash"] = json!("wrong");
    assert!(store
        .prepare_research_run(&request)
        .err()
        .unwrap()
        .starts_with("RESEARCH_INPUT_CHANGED:"));
    request["expectedInputHash"] = preview["inputHash"].clone();

    let answer = json!({
        "claims":[{"text":"资料提到入口。","citationIds":["E1"]}],
        "citations":[{"citationId":"E1","quote":"入口","range":{"start":1,"end":3}}],
        "unknowns":["未知尺寸"]
    });
    let wrap = |answer: &Value| {
        json!({"choices":[{
            "finish_reason":"stop","message":{"role":"assistant","content":answer.to_string()}
        }]})
    };
    let response = wrap(&answer);
    let response_bytes = response.to_string();
    let expected_input = preview["modelInput"].clone();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut header = String::new();
        while !header.ends_with("\r\n\r\n") {
            assert!(reader.read_line(&mut header).unwrap() > 0);
        }
        assert!(header.starts_with("POST /v1/chat/completions "));
        let header = header.to_ascii_lowercase();
        assert!(header.contains("authorization: bearer research-test-only"));
        let size = header
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let mut body = vec![0; size];
        reader.read_exact(&mut body).unwrap();
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["response_format"], json!({"type":"json_object"}));
        assert_eq!(body["max_tokens"], 2048);
        let input: Value =
            serde_json::from_str(body["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(input, expected_input);
        assert!(body["tools"].is_null());
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            response_bytes.len(), response_bytes).unwrap();
    });
    let prepare = || store.prepare_research_run(&request).unwrap().unwrap();
    let pending = prepare();
    let wire_result = pending.send().unwrap();
    server.join().unwrap();
    let draft = pending.finish(store, &wire_result).unwrap();
    let result = draft.preview().unwrap();
    assert_eq!(result["citations"][0]["range"], json!({"start":2,"end":4}));
    assert_eq!(result["claims"], answer["claims"]);
    for (field, value, code) in [
        ("citationId", json!("E2"), "RESEARCH_CITATION_UNKNOWN:"),
        ("quote", json!("雨棚"), "RESEARCH_CITATION_MISMATCH:"),
        ("range", json!({"start":2,"end":30}), "ANCHOR_RANGE:"),
    ] {
        let mut bad = answer.clone();
        bad["citations"][0][field] = value;
        assert!(prepare()
            .finish(store, &wrap(&bad))
            .err()
            .unwrap()
            .starts_with(code));
    }
    let mut unsupported = answer.clone();
    unsupported["claims"][0]["citationIds"] = json!([]);
    assert!(prepare()
        .finish(store, &wrap(&unsupported))
        .err()
        .unwrap()
        .starts_with("RESEARCH_RESPONSE_INVALID:"));
    let mut truncated = response.clone();
    truncated["choices"][0]["finish_reason"] = json!("length");
    assert!(prepare().finish(store, &truncated).is_err());
    (prepare(), response, draft)
}

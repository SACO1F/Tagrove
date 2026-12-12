use super::*;
use crate::{db::Store, fsops, model::key};
use serde_json::{json, Value};

const CONTRACT: &str = include_str!("../../scripts/search-eval/query-plan-contract.json");

#[test]
fn shared_wire_contract_and_every_public_legacy_field_round_trip() {
    let fixture: Value = serde_json::from_str(CONTRACT).unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let query: Query = serde_json::from_value(case["query"].clone()).unwrap();
        let plan = QueryPlan::from_legacy(&query);
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            case["plan"],
            "{}",
            case["id"]
        );
        let decoded: QueryPlan = serde_json::from_value(case["plan"].clone()).unwrap();
        assert_eq!(decoded, plan);
        assert_eq!(
            serde_json::to_value(decoded.to_legacy().unwrap()).unwrap(),
            serde_json::to_value(query).unwrap()
        );
    }
}

#[test]
fn one_sided_date_bounds_stay_modified_and_half_open() {
    for (from, to) in [(Some(0), None), (None, Some(1)), (Some(-1000), Some(0))] {
        let q = Query {
            from,
            to,
            ..Default::default()
        };
        let plan = QueryPlan::from_legacy(&q);
        let d = plan.constraints.date.as_ref().unwrap();
        assert_eq!(
            (d.from, d.to_exclusive, d.basis, d.timezone.as_str()),
            (from, to, DateBasis::Modified, "UTC")
        );
        let round = plan.to_legacy().unwrap();
        assert_eq!((round.from, round.to), (from, to));
    }
    assert!(QueryPlan::from_legacy(&Query::default())
        .constraints
        .date
        .is_none());
}

#[test]
fn internal_candidate_ids_cannot_be_supplied_or_leaked() {
    let payload =
        json!({"query":{"text":"社区","rankedIds":["forged"],"supplementalIds":["forged"]}});
    let wire = preview(&payload).unwrap();
    assert!(!wire.to_string().contains("forged"));
    let mut q = Query::default();
    q.ranked_ids = Some(vec!["internal".into()]);
    q.supplemental_ids = Some(vec!["internal".into()]);
    let restored = QueryPlan::from_legacy(&q).to_legacy().unwrap();
    assert!(restored.ranked_ids.is_none() && restored.supplemental_ids.is_none());
    let mut wire = wire;
    wire["options"]["rankedIds"] = json!(["forged"]);
    assert!(serde_json::from_value::<QueryPlan>(wire).is_err());
}

#[test]
fn unsupported_versions_and_future_constraints_fail_closed() {
    let mut wire = serde_json::to_value(QueryPlan::from_legacy(&Query::default())).unwrap();
    for version in [json!(0), json!(2), json!("1"), json!(null)] {
        wire["version"] = version;
        assert!(serde_json::from_value::<QueryPlan>(wire.clone()).is_err());
    }
    let base = QueryPlan::from_legacy(&Query {
        from: Some(0),
        ..Default::default()
    });
    for basis in [DateBasis::Viewed] {
        let mut plan = base.clone();
        plan.constraints.date.as_mut().unwrap().basis = basis;
        assert_eq!(plan.to_legacy().unwrap().date_basis, "viewed");
    }
    let mut plan = base.clone();
    plan.constraints.date.as_mut().unwrap().timezone = "Asia/Shanghai".into();
    assert_eq!(plan.to_legacy().unwrap().date_timezone, "Asia/Shanghai");
    let mut plan = base.clone();
    plan.constraints.project_id = Some("future-project".into());
    assert!(plan.to_legacy().is_err());
    let mut plan = base;
    plan.unresolved.push(Unresolved {
        text: "不要红色".into(),
        reason: "visual_exclusion_unsupported".into(),
    });
    assert!(plan.to_legacy().is_err());
}

#[test]
fn conflicting_retrieval_mode_cannot_be_silently_discarded() {
    let mut local = QueryPlan::from_legacy(&Query::default());
    local.retrieval = Retrieval::Supplement;
    assert!(local.to_legacy().is_err());
    let mut supplement = QueryPlan::from_legacy(&Query {
        search_mode: "semantic".into(),
        semantic_session: "opaque".into(),
        ..Default::default()
    });
    supplement.retrieval = Retrieval::Local;
    assert!(supplement.to_legacy().is_err());
}

#[test]
fn plan_endpoint_is_structured_preview_only_and_has_no_database_side_effects() {
    assert!(preview(&json!({"text":"最近30天 PDF"})).is_err());
    assert!(preview(&json!({"query":{},"plan":{}})).is_err());
    assert!(preview(&json!({"query":{"text":"x".repeat(65537)}})).is_err());
    let wire = preview(&json!({"query":{"text":"雨棚","searchMode":"unified"}})).unwrap();
    assert_eq!(wire["version"], 1);
    assert_eq!(wire["retrieval"], "local");
    assert_eq!(wire["semanticText"], "雨棚");
    assert_eq!(wire["remainderStatus"], "preserved");
}

#[test]
fn legacy_rules_do_not_claim_that_unparsed_description_is_search_text() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::open(&dir.path().join("library")).unwrap();
    let tag = s.create_tag("社区项目").unwrap();
    let anchor = crate::model::now();
    let text = "最近30天修改的 PDF，包含「社区项目」，寻找与遮雨入口有关的内容。";
    let before: i64 = s
        .conn
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    let result = s
        .natural_preview(&json!({"text":text,"anchor":anchor}))
        .unwrap();
    assert_eq!(result["query"]["kinds"], json!(["pdf"]));
    assert_eq!(result["query"]["include"], json!([tag.id]));
    assert_eq!(result["query"]["from"], anchor - 30 * 86400000i64);
    assert_eq!(result["query"]["to"], anchor + 1);
    assert_eq!(result["plan"]["rawText"], text);
    assert_eq!(result["plan"]["semanticText"], "");
    assert_eq!(result["plan"]["remainderStatus"], "unavailable");
    assert_eq!(result["plan"]["interpretedSpans"], json!([]));
    let plan: QueryPlan = serde_json::from_value(result["plan"].clone()).unwrap();
    assert_eq!(
        serde_json::to_value(plan.to_legacy().unwrap()).unwrap(),
        result["query"]
    );
    assert_eq!(
        before,
        s.conn
            .query_row("SELECT total_changes()", [], |r| r.get::<_, i64>(0))
            .unwrap()
    );
    assert_eq!(result["rules"].as_array().unwrap().len(), 3);
    assert_eq!(result["warnings"].as_array().unwrap().len(), 1);
}

#[test]
fn legacy_and_adapted_query_return_identical_evidence_filters_and_pages() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = Store::open(&dir.path().join("library")).unwrap();
    s.save_settings(&json!({"key":"folderAutoTagging","value":false}))
        .unwrap();
    let tag = s.create_tag("社区项目").unwrap();
    let mut ids = vec![];
    for i in 0..4 {
        let p = dir.path().join(format!("入口{i}.md"));
        std::fs::write(&p, "遮雨入口与无障碍坡道").unwrap();
        s.add_file_with_ai(&fsops::inspect(&p).unwrap(), false)
            .unwrap();
        let fid: String = s
            .conn
            .query_row(
                "SELECT id FROM files WHERE path=?",
                [fsops::canonical_display(&p).unwrap()],
                |r| r.get(0),
            )
            .unwrap();
        s.conn
            .execute(
                "UPDATE files SET modified=?,note=?,note_key=? WHERE id=?",
                rusqlite::params![i, "合成备注", key("合成备注"), fid],
            )
            .unwrap();
        if i % 2 == 0 {
            s.conn
                .execute(
                    "INSERT INTO file_tags(file_id,tag_id) VALUES(?,?)",
                    rusqlite::params![fid, tag.id],
                )
                .unwrap();
        }
        ids.push(fid);
    }
    s.search_control("enable").unwrap();
    while let Some(w) = s.search_next().unwrap() {
        assert!(s.search_commit(&w, crate::search::read(&w)).unwrap());
    }
    for mode in ["metadata", "content", "unified"] {
        for include in [vec![], vec![tag.id.clone()]] {
            for offset in [0, 1, 3] {
                let q = Query {
                    text: if mode == "metadata" {
                        "入口"
                    } else {
                        "坡道"
                    }
                    .into(),
                    search_mode: mode.into(),
                    include: include.clone(),
                    from: Some(0),
                    to: Some(3),
                    sort: "name".into(),
                    direction: "asc".into(),
                    limit: 1,
                    offset,
                    ..Default::default()
                };
                let adapted = QueryPlan::from_legacy(&q).to_legacy().unwrap();
                assert_eq!(s.query(&q).unwrap(), s.query(&adapted).unwrap());
            }
        }
    }
    // Serialized plans never transport server-only semantic candidates. A session
    // remains an opaque token, resolved by the unchanged API rather than this adapter.
    let q = Query {
        search_mode: "unified".into(),
        semantic_session: "opaque-test-session".into(),
        ..Default::default()
    };
    assert_eq!(QueryPlan::from_legacy(&q).retrieval, Retrieval::Supplement);
    assert_eq!(
        QueryPlan::from_legacy(&q)
            .to_legacy()
            .unwrap()
            .semantic_session,
        q.semantic_session
    );
}

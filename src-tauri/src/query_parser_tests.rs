use super::*;
const CONTRACT: &str = include_str!("../../scripts/search-eval/query-parser-contract.json");

#[test]
fn frozen_parser_dtos_and_original_utf16_spans() {
    let contract: Value = serde_json::from_str(CONTRACT).unwrap();
    let tags: Vec<Tag> = contract["tags"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| Tag {
            id: t["id"].as_str().unwrap().into(),
            name: t["name"].as_str().unwrap().into(),
            aliases: serde_json::from_value(t["aliases"].clone()).unwrap(),
            ..Default::default()
        })
        .collect();
    let cases = contract["cases"].as_array().unwrap();
    assert!(cases.len() >= 30);
    for case in cases {
        let plan = parse(
            case["text"].as_str().unwrap(),
            &tags,
            contract["anchor"].as_i64().unwrap(),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            case["plan"],
            "case {}",
            case["id"]
        );
        let units: Vec<_> = plan.raw_text.encode_utf16().collect();
        let mut last = 0;
        for span in &plan.interpreted_spans {
            assert!(span.start >= last && span.start < span.end && span.end <= units.len());
            assert!(String::from_utf16(&units[span.start..span.end]).is_ok());
            last = span.end;
        }
        if plan.unresolved.is_empty() {
            assert_eq!(plan.to_legacy().unwrap().text, plan.semantic_text);
        } else {
            assert!(plan.to_legacy().is_err());
        }
    }
}

#[test]
fn ambiguous_aliases_are_not_selected_arbitrarily() {
    let tags = vec![
        Tag {
            id: "a".into(),
            name: "甲".into(),
            aliases: vec!["参考".into()],
            ..Default::default()
        },
        Tag {
            id: "b".into(),
            name: "乙".into(),
            aliases: vec!["参考".into()],
            ..Default::default()
        },
    ];
    let plan = parse("包含「参考」", &tags, 0).unwrap();
    assert!(plan.constraints.include_tag_ids.is_empty());
    assert_eq!(plan.unresolved[0].reason, "ambiguous_tag");
}

#[test]
fn bounded_inputs_and_time_arithmetic_cannot_panic() {
    for text in ["".into(), "  ".into(), "a".repeat(257), "😀".repeat(129)] {
        assert!(parse(&text, &[], 0).is_err());
    }
    assert!(parse(&"😀".repeat(128), &[], 0).is_ok());
    assert!(parse("最近7天", &[], i64::MIN).is_err());
    assert!(parse("最近7天", &[], i64::MAX).is_err());
    assert_eq!(
        parse("最近999999999999999999999天", &[], 0)
            .unwrap()
            .unresolved[0]
            .reason,
        "date_range_unsupported"
    );
}

#[test]
fn server_rebuilds_query_and_blocks_unresolved_without_writing_or_using_a_model() {
    let d = tempfile::tempdir().unwrap();
    let mut s = crate::db::Store::open(&d.path().join("library")).unwrap();
    let tag = s.create_tag("社区项目").unwrap();
    let before: i64 = s
        .conn
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    let v = s
        .parsed_query_preview(
            &json!({"text":"PDF，包含「社区项目」，寻找与遮雨入口有关的内容。","parser":"spans"}),
        )
        .unwrap();
    assert_eq!(v["query"]["text"], "遮雨入口");
    assert_eq!(v["query"]["include"], json!([tag.id]));
    assert_eq!(v["plan"]["interpretation"], "spanRules");
    let v = s
        .parsed_query_preview(&json!({"text":"PDF，不要红色"}))
        .unwrap();
    assert!(v["query"].is_null());
    assert_eq!(v["plan"]["unresolved"][0]["reason"], "negation_unsupported");
    assert!(s
        .parsed_query_preview(&json!({"text":"PDF","anchor":i64::MIN}))
        .unwrap_err()
        .starts_with("FILTER_EXPIRED:"));
    assert!(s
        .parsed_query_preview(&json!({"text":"PDF","anchor":i64::MAX}))
        .is_err());
    assert!(s
        .parsed_query_preview(&json!({"text":"PDF","plan":{},"query":{}}))
        .is_err());
    let after: i64 = s
        .conn
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after);
    // Default legacy rules continue to expose unavailable remainder and no text.
    let old = s
        .natural_preview(&json!({"text":"PDF，寻找遮雨入口"}))
        .unwrap();
    assert_eq!(old["plan"]["remainderStatus"], "unavailable");
    assert_eq!(old["query"]["text"], "");
}

#[test]
fn consumed_utf16_slices_include_original_case_and_combining_marks() {
    let plan = parse("😀 e\u{301} pDf，入口", &[], 0).unwrap();
    assert_eq!(
        plan.interpreted_spans[0],
        InterpretedSpan {
            start: 6,
            end: 9,
            rule: "kind".into()
        }
    );
    assert_eq!(plan.semantic_text, "😀 e\u{301} 入口");
}

#[test]
fn parsed_text_and_constraints_find_only_files_in_range() {
    let d = tempfile::tempdir().unwrap();
    let mut s = crate::db::Store::open(&d.path().join("library")).unwrap();
    s.save_settings(&json!({"key":"folderAutoTagging","value":false}))
        .unwrap();
    let tag = s.create_tag("社区项目").unwrap();
    for (name, body, tagged) in [
        ("目标.md", "遮雨入口的坡道", true),
        ("无关.md", "普通门厅", true),
        ("范围外.md", "遮雨入口的坡道", false),
    ] {
        let p = d.path().join(name);
        std::fs::write(&p, body).unwrap();
        s.add_file_with_ai(&crate::fsops::inspect(&p).unwrap(), false)
            .unwrap();
        let id: String = s
            .conn
            .query_row("SELECT id FROM files WHERE name=?", [name], |r| r.get(0))
            .unwrap();
        if tagged {
            s.conn
                .execute(
                    "INSERT INTO file_tags(file_id,tag_id) VALUES(?,?)",
                    rusqlite::params![id, tag.id],
                )
                .unwrap();
        }
    }
    s.search_control("enable").unwrap();
    while let Some(w) = s.search_next().unwrap() {
        s.search_commit(&w, crate::search::read(&w)).unwrap();
    }
    let v = s
        .parsed_query_preview(&json!({"text":"文本，包含「社区项目」，寻找与遮雨入口有关的内容。"}))
        .unwrap();
    let q: Query = serde_json::from_value(v["query"].clone()).unwrap();
    let results = s.query(&q).unwrap();
    assert_eq!(results["total"], 1);
    assert_eq!(results["files"][0]["name"], "目标.md");
    assert!(results["files"][0]["contentMatch"]["snippet"]
        .as_str()
        .unwrap()
        .contains("遮雨入口"));
}

use super::*;
use crate::{
    model::{Query, Tag},
    query_merge, query_parser,
    query_plan::QueryPlan,
};
use serde_json::json;
fn ms(s: &str) -> i64 {
    DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis()
}

#[test]
fn frozen_calendar_dtos_match_both_wire_contracts() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../scripts/search-eval/query-date-contract.json"
    ))
    .unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let plan = query_parser::parse_with_timezone(
            case["text"].as_str().unwrap(),
            &[],
            case["anchor"].as_i64().unwrap(),
            case["timezone"].as_str().unwrap(),
            None,
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&plan).unwrap(),
            case["plan"],
            "{}",
            case["id"]
        );
        let reconstructed = QueryPlan::from_legacy(&plan.to_legacy().unwrap());
        assert_eq!(reconstructed.constraints.date, plan.constraints.date);
    }
}

#[test]
fn calendar_bounds_in_user_timezone_year_leap_and_dst() {
    let cases = [
        (
            "今天",
            "2026-10-23T01:00:00Z",
            "Asia/Shanghai",
            "2026-10-22T16:00:00Z",
            "2026-10-23T16:00:00Z",
        ),
        (
            "今天",
            "2026-01-01T01:00:00Z",
            "America/Los_Angeles",
            "2025-12-31T08:00:00Z",
            "2026-01-01T08:00:00Z",
        ),
        (
            "上个月",
            "2026-01-01T01:00:00Z",
            "Asia/Shanghai",
            "2025-11-30T16:00:00Z",
            "2025-12-31T16:00:00Z",
        ),
        (
            "上个月",
            "2024-03-15T12:00:00Z",
            "UTC",
            "2024-02-01T00:00:00Z",
            "2024-03-01T00:00:00Z",
        ),
        (
            "本月",
            "2026-12-15T12:00:00Z",
            "UTC",
            "2026-12-01T00:00:00Z",
            "2027-01-01T00:00:00Z",
        ),
        (
            "去年",
            "2026-01-01T12:00:00Z",
            "UTC",
            "2025-01-01T00:00:00Z",
            "2026-01-01T00:00:00Z",
        ),
        (
            "今年",
            "2026-10-23T12:00:00Z",
            "UTC",
            "2026-01-01T00:00:00Z",
            "2027-01-01T00:00:00Z",
        ),
        (
            "上周",
            "2026-10-23T01:00:00Z",
            "Asia/Shanghai",
            "2026-10-11T16:00:00Z",
            "2026-10-18T16:00:00Z",
        ),
        (
            "今天",
            "2026-03-08T12:00:00Z",
            "America/New_York",
            "2026-03-08T05:00:00Z",
            "2026-03-09T04:00:00Z",
        ),
        (
            "今天",
            "2026-11-01T12:00:00Z",
            "America/New_York",
            "2026-11-01T04:00:00Z",
            "2026-11-02T05:00:00Z",
        ),
        (
            "今天",
            "2026-10-23T01:00:00Z",
            "Asia/Kathmandu",
            "2026-10-22T18:15:00Z",
            "2026-10-23T18:15:00Z",
        ),
    ];
    for (period, anchor, zone, from, to) in cases {
        let d = range(period, ms(anchor), zone, DateBasis::Added).unwrap();
        assert_eq!(
            (d.from, d.to_exclusive),
            (Some(ms(from)), Some(ms(to))),
            "{period} {zone}"
        );
        assert_eq!(d.basis, DateBasis::Added);
        assert_eq!(d.timezone, zone);
    }
}
#[test]
fn invalid_zones_skipped_midnight_and_extreme_anchors_fail_closed() {
    assert!(timezone("UTC+8").is_err());
    assert!(range("今天", i64::MAX, "UTC", DateBasis::Modified).is_err());
    assert!(range(
        "昨天",
        ms("2011-12-30T12:00:00Z"),
        "Pacific/Apia",
        DateBasis::Modified
    )
    .is_err());
}
#[test]
fn parser_distinguishes_modified_added_viewed_and_explicit_conflict() {
    let anchor = ms("2026-10-23T01:00:00Z");
    let plan = query_parser::parse_with_timezone(
        "今天加入的 PDF，寻找雨棚",
        &[],
        anchor,
        "Asia/Shanghai",
        None,
    )
    .unwrap();
    assert_eq!(
        plan.constraints.date.as_ref().unwrap().basis,
        DateBasis::Added
    );
    assert_eq!(plan.semantic_text, "雨棚");
    assert!(plan.unresolved.is_empty());
    assert_eq!(plan.to_legacy().unwrap().date_basis, "added");
    let modified =
        query_parser::parse_with_timezone("今天修改的 PDF", &[], anchor, "Asia/Shanghai", None)
            .unwrap();
    assert_eq!(
        modified.constraints.date.unwrap().basis,
        DateBasis::Modified
    );
    let viewed =
        query_parser::parse_with_timezone("最近7天看过的 PDF", &[], anchor, "Asia/Shanghai", None)
            .unwrap();
    assert_eq!(
        viewed.constraints.date.as_ref().unwrap().basis,
        DateBasis::Viewed
    );
    assert!(viewed.unresolved.is_empty());
    let conflict = query_parser::parse_with_timezone(
        "今天加入的 PDF",
        &[],
        anchor,
        "Asia/Shanghai",
        Some(DateBasis::Modified),
    )
    .unwrap();
    assert!(conflict
        .unresolved
        .iter()
        .any(|v| v.reason == "date_basis_conflict"));
    assert!(conflict.to_legacy().is_err());
    assert!(
        query_parser::parse_with_timezone("今天", &[], anchor, "UTC", Some(DateBasis::Viewed))
            .is_ok()
    );
    let old = query_parser::parse("今天修改的 PDF", &[], anchor).unwrap();
    assert!(old.constraints.date.is_none());
}
fn tags() -> Vec<Tag> {
    vec![
        Tag {
            id: "a".into(),
            name: "甲".into(),
            ..Default::default()
        },
        Tag {
            id: "b".into(),
            name: "乙".into(),
            ..Default::default()
        },
    ]
}
fn parsed(text: &str) -> QueryPlan {
    query_parser::parse_with_timezone(
        text,
        &tags(),
        ms("2026-10-23T01:00:00Z"),
        "Asia/Shanghai",
        None,
    )
    .unwrap()
}
#[test]
fn merge_intersects_types_dates_and_preserves_directory_source_status() {
    for mode in ["metadata", "content"] {
        let base = Query {
            search_mode: mode.into(),
            ..Default::default()
        };
        let result = query_merge::merge(parsed("雨棚"), &base, &tags())
            .to_legacy()
            .unwrap();
        assert_eq!(result.search_mode, mode);
        assert_eq!(result.text, "雨棚");
    }
    let base = Query {
        scope: "starred".into(),
        kinds: vec!["pdf".into(), "text".into()],
        include: vec!["a".into()],
        mode: "all".into(),
        from: Some(ms("2026-10-23T00:00:00Z")),
        to: Some(ms("2026-10-24T00:00:00Z")),
        directory: "D:\\合成".into(),
        recursive: true,
        source_host: "example.org".into(),
        status: "available".into(),
        offset: 20,
        limit: 24,
        ..Default::default()
    };
    let p = query_merge::merge(parsed("今天 PDF，排除「乙」"), &base, &tags());
    assert!(p.unresolved.is_empty());
    let q = p.to_legacy().unwrap();
    assert_eq!(q.include, vec!["a"]);
    assert_eq!(q.exclude, vec!["b"]);
    assert_eq!(q.kinds, vec!["pdf"]);
    assert_eq!(q.from, base.from);
    assert_eq!(q.to, Some(ms("2026-10-23T16:00:00Z")));
    assert_eq!(q.directory, base.directory);
    assert_eq!(q.source_host, base.source_host);
    assert!(q.recursive);
    assert_eq!(q.status, base.status);
    assert_eq!(q.offset, 0);
    assert_eq!(q.limit, 24);
}
#[test]
fn merge_blocks_empty_or_unrepresentable_intersections() {
    let scenarios = [
        (
            Query {
                kinds: vec!["image".into()],
                ..Default::default()
            },
            "PDF",
            "merge_kind_conflict",
        ),
        (
            Query {
                scope: "starred".into(),
                ..Default::default()
            },
            "待整理",
            "merge_scope_conflict",
        ),
        (
            Query {
                include: vec!["a".into()],
                ..Default::default()
            },
            "排除「甲」",
            "tag_conflict",
        ),
        (
            Query {
                include: vec!["a".into(), "b".into()],
                mode: "any".into(),
                ..Default::default()
            },
            "包含「甲」",
            "merge_tag_logic",
        ),
        (
            Query {
                include: vec!["missing".into()],
                ..Default::default()
            },
            "PDF",
            "merge_tag_missing",
        ),
        (
            Query {
                from: Some(0),
                to: Some(1),
                ..Default::default()
            },
            "今天",
            "merge_date_empty",
        ),
        (
            Query {
                from: Some(0),
                date_basis: "added".into(),
                ..Default::default()
            },
            "今天修改的",
            "merge_date_basis_conflict",
        ),
        (
            Query {
                text: "旧查询".into(),
                ..Default::default()
            },
            "新查询",
            "merge_text_conflict",
        ),
        (
            Query {
                semantic_session: "opaque".into(),
                ..Default::default()
            },
            "PDF",
            "merge_semantic_session",
        ),
    ];
    for (base, text, reason) in scenarios {
        let p = query_merge::merge(parsed(text), &base, &tags());
        assert!(p.unresolved.iter().any(|v| v.reason == reason), "{reason}");
        assert!(p.to_legacy().is_err());
    }
}
#[test]
fn database_uses_added_column_and_excludes_upper_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = crate::db::Store::open(&dir.path().join("library")).unwrap();
    for (name, added, modified) in [
        ("加入命中.txt", 100, 1000),
        ("修改命中.txt", 1000, 100),
        ("上界.txt", 101, 101),
    ] {
        let p = dir.path().join(name);
        std::fs::write(&p, "合成").unwrap();
        s.add_file_with_ai(&crate::fsops::inspect(&p).unwrap(), false)
            .unwrap();
        s.conn
            .execute(
                "UPDATE files SET added=?,modified=? WHERE name=?",
                rusqlite::params![added, modified, name],
            )
            .unwrap();
    }
    let q = Query {
        from: Some(100),
        to: Some(101),
        limit: 20,
        ..Default::default()
    };
    assert_eq!(s.query(&q).unwrap()["files"][0]["name"], "修改命中.txt");
    let added = Query {
        date_basis: "added".into(),
        ..q.clone()
    };
    let result = s.query(&added).unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["files"][0]["name"], "加入命中.txt");
    assert_eq!(
        s.query(&Query {
            date_basis: "viewed".into(),
            ..q
        })
        .unwrap()["total"],
        0
    );
    assert_eq!(
        QueryPlan::from_legacy(&added)
            .to_legacy()
            .unwrap()
            .date_basis,
        "added"
    );
}
#[test]
fn request_requires_timezone_and_merge_base_and_remains_read_only() {
    let d = tempfile::tempdir().unwrap();
    let s = crate::db::Store::open(&d.path().join("library")).unwrap();
    assert!(s
        .parsed_query_preview(&json!({"text":"今天","parser":"dates"}))
        .is_err());
    assert!(s
        .parsed_query_preview(&json!({"text":"今天","parser":"dates","timezone":"Invalid/Zone"}))
        .is_err());
    assert!(s
        .parsed_query_preview(
            &json!({"text":"今天","parser":"dates","timezone":"UTC","mode":"merge"})
        )
        .is_err());
    let before: i64 = s
        .conn
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    let v=s.parsed_query_preview(&json!({"text":"今天加入的 PDF","parser":"dates","timezone":"Asia/Shanghai","mode":"merge","baseQuery":{"kinds":["image"]}})).unwrap();
    assert!(v["query"].is_null());
    assert!(!v["plan"]["unresolved"].as_array().unwrap().is_empty());
    let after: i64 = s
        .conn
        .query_row("SELECT total_changes()", [], |r| r.get(0))
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn added_time_collections_cannot_be_silently_read_as_modified_by_older_versions() {
    let d = tempfile::tempdir().unwrap();
    let mut s = crate::db::Store::open(d.path()).unwrap();
    let mut q = Query {
        scope: "all".into(),
        mode: "all".into(),
        sort: "relevance".into(),
        direction: "desc".into(),
        date_basis: "added".into(),
        from: Some(1),
        ..Default::default()
    };
    assert!(s
        .collection_save(&json!({"name":"加入时间","query":q}))
        .unwrap_err()
        .starts_with("COLLECTION_DATE_BASIS:"));
    q.date_basis.clear();
    q.date_timezone = "Asia/Shanghai".into();
    let saved = s
        .collection_save(&json!({"name":"修改时间","query":q}))
        .unwrap();
    assert_eq!(saved["query"]["from"], 1);
    assert_eq!(saved["query"]["dateTimezone"], "Asia/Shanghai");
}

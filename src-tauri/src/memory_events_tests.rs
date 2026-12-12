use super::*;
#[test]
fn downgraded_header_cannot_hide_new_authority_tables() {
    let (_d, s, _f) = fixture();
    s.conn.pragma_update(None, "user_version", 8).unwrap();
    assert!(crate::db::validate_database(&s.conn)
        .unwrap_err()
        .starts_with("BACKUP_INVALID"));
    let path = s.root.join("forged-version.sqtagbackup");
    assert!(s.export_backup(&path).is_err());
    assert!(!path.exists());
}
#[test]
fn upgrading_v8_preserves_projects_and_does_not_infer_history() {
    let (d, mut s, f) = fixture();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"旧项目"}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":f,"expectedVersion":1,"expectedMemberVersion":0,"intent":"已有用途","state":"adopted"})).unwrap();
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;DROP TABLE board_edges;DROP TABLE board_nodes;DROP TABLE boards;DELETE FROM schema_migrations WHERE version=11;DROP TABLE operation_compensations;DROP TABLE evidence_operations;DROP TABLE evidence_refs;DELETE FROM schema_migrations WHERE version=10;DROP TABLE memory_events;DROP TABLE memory_ranges;DROP TABLE memory_settings;DELETE FROM schema_migrations WHERE version=9;PRAGMA user_version=8;").unwrap();
    std::fs::remove_file(s.root.join("backups/before-memory-schema-v8.sqlite")).unwrap();
    drop(s);
    let s = Store::open(&d.path().join("library")).unwrap();
    let detail = s
        .projects_read("projects.get", &json!({"id":p["id"]}))
        .unwrap();
    assert_eq!(detail["members"][0]["intent"], "已有用途");
    assert_eq!(status(&s.conn).unwrap()["enabled"], false);
    assert_eq!(count(&s, "viewed"), 0);
    let snapshot = Connection::open(s.root.join("backups/before-memory-schema-v8.sqlite")).unwrap();
    assert_eq!(
        snapshot
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
}
#[test]
fn memory_migration_failure_rolls_back_all_new_tables() {
    let (_d, s, _f) = fixture();
    crate::question_matches::drop_schema(&s.conn);
    s.conn.execute_batch("DROP TABLE questions;DELETE FROM schema_migrations WHERE version=13;DROP TABLE board_operations;DELETE FROM schema_migrations WHERE version=12;DROP TABLE board_edges;DROP TABLE board_nodes;DROP TABLE boards;DELETE FROM schema_migrations WHERE version=11;DROP TABLE operation_compensations;DROP TABLE evidence_operations;DROP TABLE evidence_refs;DELETE FROM schema_migrations WHERE version=10;DROP TABLE memory_events;DROP TABLE memory_ranges;DROP TABLE memory_settings;DELETE FROM schema_migrations WHERE version=9;PRAGMA user_version=8;CREATE TABLE memory_events(blocker TEXT);").unwrap();
    assert!(migrate(&s.conn).is_err());
    assert_eq!(
        s.conn
            .pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
            .unwrap(),
        8
    );
    assert_eq!(
        s.conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='memory_settings'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
use crate::{fsops, query_plan::DateBasis};
fn fixture() -> (fsops::TmpDir, Store, String) {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let p = d.path().join("record.txt");
    std::fs::write(&p, "Observed content").unwrap();
    s.add_file_with_ai(&fsops::inspect(&p).unwrap(), false)
        .unwrap();
    let fid = s
        .conn
        .query_row("SELECT id FROM files LIMIT 1", [], |r| r.get(0))
        .unwrap();
    (d, s, fid)
}
fn enable(s: &mut Store) {
    let v = status(&s.conn).unwrap()["version"].clone();
    s.memory_settings(&json!({"expectedVersion":v,"enabled":true,"retentionDays":90}))
        .unwrap();
}
fn begin(s: &mut Store, fid: &str) -> String {
    let f = s.file_metadata(fid).unwrap();
    s.memory_view(
        "memory.view.begin",
        &json!({"id":fid,"revision":f.revision,"identity":f.identity}),
        true,
    )
    .unwrap()["token"]
        .as_str()
        .unwrap()
        .into()
}
fn mature(s: &mut Store, token: &str) {
    let e = s.viewing.sessions.get_mut(token).unwrap();
    e.started = Instant::now() - Duration::from_millis(2100);
    e.last = Instant::now();
}
fn count(s: &Store, kind: &str) -> i64 {
    s.conn
        .query_row(
            "SELECT COUNT(*) FROM memory_events WHERE kind=?",
            [kind],
            |r| r.get(0),
        )
        .unwrap()
}
#[test]
fn opt_in_threshold_foreground_liveness_and_sliding_dedup_are_enforced() {
    let (_d, mut s, f) = fixture();
    let file = s.file_metadata(&f).unwrap();
    assert!(s
        .memory_view(
            "memory.view.begin",
            &json!({"id":f,"revision":file.revision,"identity":file.identity}),
            true
        )
        .unwrap()["token"]
        .is_null());
    enable(&mut s);
    let t = begin(&mut s, &f);
    assert_eq!(
        s.memory_view("memory.view.pulse", &json!({"token":t}), true)
            .unwrap()["recorded"],
        false
    );
    mature(&mut s, &t);
    assert_eq!(
        s.memory_view("memory.view.pulse", &json!({"token":t}), true)
            .unwrap()["recorded"],
        true
    );
    assert_eq!(count(&s, "viewed"), 1);
    let again = begin(&mut s, &f);
    mature(&mut s, &again);
    assert_eq!(
        s.memory_view("memory.view.pulse", &json!({"token":again}), true)
            .unwrap()["recorded"],
        false
    );
    s.conn
        .execute("UPDATE memory_events SET occurred_at=occurred_at-31000", [])
        .unwrap();
    let next = begin(&mut s, &f);
    mature(&mut s, &next);
    s.memory_view("memory.view.pulse", &json!({"token":next}), true)
        .unwrap();
    assert_eq!(count(&s, "viewed"), 2);
}
#[test]
fn blur_heartbeat_gap_and_forged_timestamp_cannot_create_views() {
    let (_d, mut s, f) = fixture();
    enable(&mut s);
    let t = begin(&mut s, &f);
    mature(&mut s, &t);
    s.memory_view("memory.view.pulse", &json!({"token":t}), false)
        .unwrap();
    assert_eq!(count(&s, "viewed"), 0);
    let t = begin(&mut s, &f);
    mature(&mut s, &t);
    s.viewing.sessions.get_mut(&t).unwrap().last = Instant::now() - Duration::from_secs(2);
    assert_eq!(
        s.memory_view("memory.view.pulse", &json!({"token":t}), true)
            .unwrap()["expired"],
        true
    );
    assert!(s
        .memory_view(
            "memory.view.pulse",
            &json!({"token":"forged","occurredAt":1}),
            true
        )
        .is_err());
    assert_eq!(count(&s, "viewed"), 0);
}
#[test]
fn revision_change_and_cross_connection_consent_change_invalidate_tokens() {
    let (d, mut s, f) = fixture();
    enable(&mut s);
    let t = begin(&mut s, &f);
    mature(&mut s, &t);
    s.conn
        .execute("UPDATE files SET revision='changed' WHERE id=?", [&f])
        .unwrap();
    assert!(s
        .memory_view("memory.view.pulse", &json!({"token":t}), true)
        .unwrap_err()
        .starts_with("FILE_CHANGED"));
    let t = begin(&mut s, &f);
    mature(&mut s, &t);
    let mut other = Store::open(&d.path().join("library")).unwrap();
    let v = status(&other.conn).unwrap()["version"].clone();
    other
        .memory_settings(&json!({"expectedVersion":v,"enabled":false,"retentionDays":90}))
        .unwrap();
    assert_eq!(
        s.memory_view("memory.view.pulse", &json!({"token":t}), true)
            .unwrap()["expired"],
        true
    );
    assert_eq!(count(&s, "viewed"), 0);
}
#[test]
fn reading_positions_open_original_and_adoption_are_not_viewed_history() {
    let (_d, mut s, f) = fixture();
    enable(&mut s);
    s.conn
        .execute(
            "INSERT INTO reader_states VALUES(?,?,?,'{}',?)",
            params![f, "revision", "identity", now()],
        )
        .unwrap();
    s.memory_open_original(&f).unwrap();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"事件项目"}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":f,"expectedVersion":1,"expectedMemberVersion":0,"intent":"explicit decision","state":"adopted"})).unwrap();
    assert_eq!(count(&s, "open_original"), 1);
    assert_eq!(count(&s, "project_added"), 1);
    assert_eq!(count(&s, "adopted"), 1);
    assert_eq!(count(&s, "viewed"), 0);
    assert_eq!(
        s.query(&Query {
            date_basis: "viewed".into(),
            ..Default::default()
        })
        .unwrap()["total"],
        0
    );
}
#[test]
fn viewed_queries_use_event_ranges_timezone_and_file_kind_before_retrieval() {
    let (_d, mut s, f) = fixture();
    enable(&mut s);
    let range =
        crate::query_dates::range("今天", now(), "Asia/Shanghai", DateBasis::Viewed).unwrap();
    append(
        &s.conn,
        &f,
        None,
        "viewed",
        "fixture",
        "fixture-event",
        now(),
    )
    .unwrap();
    let q = Query {
        date_basis: "viewed".into(),
        date_timezone: "Asia/Shanghai".into(),
        from: range.from,
        to: range.to_exclusive,
        ..Default::default()
    };
    let result = s.query(&q).unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["viewHistory"]["completeHistory"], false);
    assert_eq!(
        s.query(&Query {
            kinds: vec!["image".into()],
            ..q.clone()
        })
        .unwrap()["total"],
        0
    );
    assert_eq!(
        s.query(&Query {
            to: Some(now() - 10000),
            ..q
        })
        .unwrap()["total"],
        0
    );
    let p = crate::query_parser::parse_with_timezone(
        "最近7天看过的图片",
        &[],
        now(),
        "Asia/Shanghai",
        None,
    )
    .unwrap();
    assert!(p.unresolved.is_empty(), "{:?}", p.unresolved);
    assert_eq!(p.to_legacy().unwrap().date_basis, "viewed");
    assert_eq!(p.constraints.kinds, vec!["image"]);
    let neg =
        crate::query_parser::parse_with_timezone("最近7天没看过的图片", &[], now(), "UTC", None)
            .unwrap();
    assert!(!neg.unresolved.is_empty());
}
#[test]
fn pause_clear_and_retention_report_real_gaps_without_backfill() {
    let (_d, mut s, f) = fixture();
    enable(&mut s);
    append(
        &s.conn,
        &f,
        None,
        "viewed",
        "fixture",
        "old",
        now() - 100 * 86400000,
    )
    .unwrap();
    prune(&s.conn, now()).unwrap();
    assert_eq!(count(&s, "viewed"), 0);
    let v = status(&s.conn).unwrap()["version"].clone();
    s.memory_settings(&json!({"expectedVersion":v,"enabled":false,"retentionDays":90}))
        .unwrap();
    enable(&mut s);
    assert_eq!(
        status(&s.conn).unwrap()["ranges"].as_array().unwrap().len(),
        2
    );
    let v = status(&s.conn).unwrap()["version"].clone();
    s.memory_clear(&json!({"expectedVersion":v})).unwrap();
    assert_eq!(
        status(&s.conn).unwrap()["ranges"].as_array().unwrap().len(),
        1
    );
    assert_eq!(count(&s, "viewed"), 0);
    assert!(s
        .memory_clear(&json!({"expectedVersion":v}))
        .unwrap_err()
        .starts_with("VERSION_CONFLICT"));
}
#[test]
fn project_event_failure_rolls_back_business_and_outbox() {
    let (_d, mut s, f) = fixture();
    enable(&mut s);
    let p = s
        .projects_mutate("projects.create", &json!({"name":"原子事件"}))
        .unwrap()["project"]
        .clone();
    s.conn.execute_batch("CREATE TEMP TRIGGER fail_event BEFORE INSERT ON memory_events BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
    assert!(s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":f,"expectedVersion":1,"expectedMemberVersion":0,"intent":"","state":"adopted"})).is_err());
    assert_eq!(
        s.projects_read("projects.get", &json!({"id":p["id"]}))
            .unwrap()["total"],
        0
    );
    assert_eq!(
        s.conn
            .query_row("SELECT COUNT(*) FROM index_outbox", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
}
#[test]
fn backup_preserves_events_but_never_reenables_recording_and_upgrade_has_snapshot() {
    let (d, mut s, f) = fixture();
    enable(&mut s);
    append(&s.conn, &f, None, "viewed", "fixture", "backup", now()).unwrap();
    let path = d.path().join("history.sqtagbackup");
    s.export_backup(&path).unwrap();
    assert_eq!(status(&s.conn).unwrap()["enabled"], true);
    let mut restored = Store::open(&d.path().join("restored")).unwrap();
    restored.restore_backup(&path).unwrap();
    assert_eq!(status(&restored.conn).unwrap()["enabled"], false);
    assert_eq!(count(&restored, "viewed"), 1);
    assert_eq!(
        status(&restored.conn).unwrap()["ranges"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(s
        .root
        .join("backups/before-memory-schema-v8.sqlite")
        .exists());
    assert_eq!(
        status(&Store::open(&d.path().join("restored")).unwrap().conn).unwrap()["enabled"],
        false
    );
}

#[test]
fn viewing_synonyms_do_not_turn_negations_into_modified_filters(){for phrase in ["最近7天没有看过的图片","今天未曾看过的图片","今天从未查看过的图片"]{let p=crate::query_parser::parse_with_timezone(phrase,&[],now(),"Asia/Shanghai",None).unwrap();assert!(!p.unresolved.is_empty(),"{phrase}");}for phrase in ["今天查看过的图片","看过的图片"]{let p=crate::query_parser::parse_with_timezone(phrase,&[],now(),"Asia/Shanghai",None).unwrap();assert!(p.unresolved.is_empty(),"{phrase}");assert_eq!(p.to_legacy().unwrap().date_basis,"viewed");}}

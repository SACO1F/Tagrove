use super::*;
use crate::fsops::{inspect, TmpDir};
use std::{fs, path::Path};

fn create(store: &Mutex<Store>, state: &str) -> Value {
    store
        .lock()
        .unwrap()
        .questions_mutate(
            "questions.create",
            &json!({
                "text":"雨棚","scope":{"kind":"library"},"state":state,"intervalMinutes":15
            }),
        )
        .unwrap()["question"]
        .clone()
}

fn add(store: &Mutex<Store>, path: &Path, body: &str) -> String {
    fs::write(path, body).unwrap();
    let file = inspect(path).unwrap();
    let mut store = store.lock().unwrap();
    assert!(store.add_file_with_ai(&file, false).unwrap());
    store
        .conn
        .query_row("SELECT id FROM files WHERE path=?", [&file.path], |r| {
            r.get(0)
        })
        .unwrap()
}

fn summary_rows(store: &Mutex<Store>, question: &Value) -> Vec<Value> {
    store
        .lock()
        .unwrap()
        .question_summaries(&json!({"id":question["id"]}))
        .unwrap()["summaries"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn cadence_and_pause_only_publish_meaningful_summaries() {
    let dir = TmpDir::new();
    let store = Mutex::new(Store::open(&dir.path().join("library")).unwrap());
    let q = create(&store, "active");
    let paused = create(&store, "paused");
    let a = dir.path().join("雨棚-a.txt");
    let b = dir.path().join("雨棚-b.txt");
    let aid = add(&store, &a, "同一份原文");
    let first = run_due(&store, || 1_000).unwrap().unwrap();
    assert_eq!(summary_rows(&store, &q)[0]["newCount"], 1);
    let bid = add(&store, &b, "同一份原文");
    let interval = 15 * 60_000;
    assert_eq!(run_due(&store, || interval).unwrap(), None);
    assert_eq!(run_due(&store, || interval + 1_000).unwrap(), None);
    assert_eq!(summary_rows(&store, &q).len(), 1);
    assert!(summary_rows(&store, &paused).is_empty());
    let paused_cursor: i64 = store
        .lock()
        .unwrap()
        .conn
        .query_row(
            "SELECT generation FROM question_progress WHERE question_id=?",
            [paused["id"].as_str().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(paused_cursor, 0);

    fs::write(&a, "另一份原文，内容确实有变化").unwrap();
    fs::write(&b, "另一份原文，内容确实有变化").unwrap();
    {
        let mut store = store.lock().unwrap();
        store.refresh_metadata(&aid).unwrap();
        store.refresh_metadata(&bid).unwrap();
    }
    let second = run_due(&store, || 2 * interval + 1_000).unwrap().unwrap();
    let rows = summary_rows(&store, &q);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], second);
    assert_eq!(rows[0]["newCount"], 1);
    assert_eq!(rows[0]["invalidatedCount"], 1);
    let older = store
        .lock()
        .unwrap()
        .question_summaries(&json!({"id":q["id"],"beforeId":second}))
        .unwrap();
    assert_eq!(older["summaries"][0]["id"], first);
    assert_eq!(run_due(&store, || 3 * interval + 1_000).unwrap(), None);
    assert_eq!(summary_rows(&store, &q), rows);
}

#[test]
fn unreadable_candidates_back_off_and_do_not_block_later_files() {
    let dir = TmpDir::new();
    let store = Mutex::new(Store::open(&dir.path().join("library")).unwrap());
    let q = create(&store, "active");
    for index in 0..8 {
        let path = dir.path().join(format!("雨棚-{index}.txt"));
        add(&store, &path, "暂时读不到的原件");
        fs::rename(&path, path.with_extension("moved")).unwrap();
    }
    add(&store, &dir.path().join("雨棚-ready.txt"), "可以读取的原件");
    assert_eq!(run_due(&store, || 1_000).unwrap(), None);
    assert_eq!(run_due(&store, || 1_000 + RETRY_MS - 1).unwrap(), None);
    assert!(run_due(&store, || 1_000 + RETRY_MS).unwrap().is_some());
    assert_eq!(summary_rows(&store, &q).len(), 1);
    let pending: i64 = store
        .lock()
        .unwrap()
        .conn
        .query_row("SELECT count(*) FROM question_candidates", [], |r| r.get(0))
        .unwrap();
    assert_eq!(pending, 8);
}

#[test]
fn failure_keeps_pending_work_and_restore_invalidates_a_live_lease() {
    let dir = TmpDir::new();
    let store = Mutex::new(Store::open(&dir.path().join("library")).unwrap());
    let q = create(&store, "active");
    add(&store, &dir.path().join("雨棚.txt"), "测试原件");
    store.lock().unwrap().conn.execute_batch(
        "CREATE TEMP TRIGGER reject_summary BEFORE INSERT ON question_summaries BEGIN SELECT RAISE(ABORT,'summary failure'); END;"
    ).unwrap();
    assert!(run_due(&store, || 1_000).is_err());
    assert!(summary_rows(&store, &q).is_empty());
    assert!(store
        .lock()
        .unwrap()
        .question_findings(&json!({"id":q["id"]}))
        .unwrap()["findings"]
        .as_array()
        .unwrap()
        .is_empty());
    assert_eq!(run_due(&store, || 1_000 + RETRY_MS - 1).unwrap(), None);
    store
        .lock()
        .unwrap()
        .conn
        .execute_batch("DROP TRIGGER reject_summary")
        .unwrap();
    let summary = run_due(&store, || 1_000 + RETRY_MS).unwrap().unwrap();
    let path = dir.path().join("with-summary.sqtagbackup");
    let mut locked = store.lock().unwrap();
    let claim = claim_due(&mut locked, 1_000 + RETRY_MS + 15 * 60_000)
        .unwrap()
        .unwrap();
    let request = json!({"id":q["id"],"expectedVersion":q["version"]});
    let batch = locked
        .question_match_plan(&request)
        .unwrap()
        .unwrap()
        .evaluate();
    locked.export_backup(&path).unwrap();
    locked.restore_backup(&path).unwrap();
    assert!(locked
        .question_match_commit_checked(batch, Some(&claim.lease))
        .unwrap()
        .is_none());
    drop(locked);
    assert_eq!(summary_rows(&store, &q)[0]["id"], summary);
}

#[test]
fn upgrades_schema_15_without_fabricating_summaries() {
    let dir = TmpDir::new();
    let root = dir.path().join("library");
    let store = Mutex::new(Store::open(&root).unwrap());
    let q = create(&store, "active");
    let locked = store.into_inner().unwrap();
    drop_schema(&locked.conn);
    locked.conn.pragma_update(None, "user_version", 15).unwrap();
    locked.validate().unwrap();
    drop(locked);
    let upgraded = Mutex::new(Store::open(&root).unwrap());
    assert_eq!(run_due(&upgraded, || 1_000).unwrap(), None);
    assert!(summary_rows(&upgraded, &q).is_empty());
}

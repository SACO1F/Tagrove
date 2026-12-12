use super::*;
use crate::{fsops, search};
use std::fs;
struct F {
    dir: fsops::TmpDir,
    s: Store,
}
impl F {
    fn new() -> Self {
        let dir = fsops::TmpDir::new();
        let s = Store::open(&dir.path().join("library")).unwrap();
        s.search_control("enable").unwrap();
        s.semantic_save(&json!({"config":{"enabled":true,"endpoint":"http://127.0.0.1:9999/v1","model":"batches"},"consent":true})).unwrap();
        Self { dir, s }
    }
    fn add(&mut self, name: &str, body: &[u8]) -> String {
        let p = self.dir.path().join(name);
        fs::write(&p, body).unwrap();
        self.s.add_file(&fsops::inspect(&p).unwrap()).unwrap();
        self.drain();
        self.s
            .conn
            .query_row(
                "SELECT id FROM files WHERE path=?",
                [p.to_string_lossy().as_ref()],
                |r| r.get(0),
            )
            .unwrap()
    }
    fn drain(&mut self) {
        while let Some(w) = self.s.search_next().unwrap() {
            self.s.search_commit(&w, search::read(&w)).unwrap();
        }
    }
    fn config(&self, change: impl FnOnce(&mut Config)) {
        let mut c = self.s.semantic_config().unwrap();
        change(&mut c);
        self.s
            .semantic_save(&json!({"config":c,"consent":true}))
            .unwrap();
    }
    fn start(&self, p: &Value, c: &Config) -> i64 {
        let g = self.s.semantic_begin().unwrap();
        self.s.conn.execute("INSERT INTO semantic.runs(generation,model_key,plan,state) VALUES(?,?,?,'running')",params![g,c.stamp(),p.to_string()]).unwrap();
        g
    }
    fn execute(&mut self, ids: &[String], mode: &str, encode: impl Fn(&str) -> Vec<f32>) -> Value {
        let (p, works, c) = plan(&self.s, Some(ids), mode).unwrap();
        let g = self.start(&p, &c);
        for mut w in works {
            self.s.semantic_prepare_reuse(&mut w, &c).unwrap();
            let inputs = w.inputs();
            for batch in inputs.chunks(c.batch_size) {
                assert!(self.s.semantic_reserve_batch(&w, &c, g, batch).unwrap());
                let fresh = batch.iter().map(|v| encode(v)).collect::<Vec<_>>();
                assert!(self
                    .s
                    .semantic_checkpoint(&w, &c, g, batch, &fresh)
                    .unwrap());
                w.accept(batch, &fresh).unwrap();
            }
            if w.cached_vectors.iter().all(Option::is_some) {
                assert!(self
                    .s
                    .semantic_commit(&w, &c, g, &w.complete(&[], &[]).unwrap())
                    .unwrap());
            }
        }
        p
    }
}
fn paragraphs(count: usize) -> String {
    (0..count)
        .map(|i| {
            format!(
                "Unique{i:03} {}",
                char::from(b'a' + i as u8 % 26).to_string().repeat(480)
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
#[test]
fn detached_preview_is_read_only_and_does_not_interrupt_running_jobs() {
    let mut f = F::new();
    let id = f.add("detached.txt", b"read only projection");
    let (p, _, c) = plan(&f.s, Some(&[id.clone()]), "update").unwrap();
    f.start(&p, &c);
    let writer = rusqlite::Connection::open(f.s.root.join("library.sqlite")).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    let detached = crate::semantic::planner(&f.s.root).unwrap();
    assert_eq!(
        plan(&detached, Some(&[id]), "update").unwrap().0["requests"],
        1
    );
    assert!(detached
        .conn
        .execute("DELETE FROM semantic.embeddings", [])
        .is_err());
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(
        f.s.semantic_batch_status().unwrap()["lastRun"]["state"],
        "running"
    );
}
#[test]
fn chunks_find_long_document_detail_outside_legacy_samples() {
    let mut f = F::new();
    let mut parts = (0..40)
        .map(|i| format!("Paragraph{i:03} {}", "ordinary ".repeat(55)))
        .collect::<Vec<_>>();
    parts[8] = format!("QuarterNeedle {}", "detail ".repeat(60));
    let id = f.add("long.txt", parts.join("\n\n").as_bytes());
    let p = f.execute(&[id.clone()], "update", |v| {
        if v.contains("QuarterNeedle") {
            vec![1., 0.]
        } else {
            vec![0., 1.]
        }
    });
    assert!(p["coverage"]["projectedChunks"].as_u64().unwrap() > 3);
    let c = f.s.semantic_config().unwrap();
    let hits = f.s.semantic_rank(&c, &[1., 0.]).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, id);
    assert!(hits[0].snippet.contains("QuarterNeedle"));
    let anchor =
        f.s.sample_anchor(
            &f.s.file_metadata(&id).unwrap(),
            hits[0].start,
            &hits[0].snippet,
        )
        .unwrap();
    assert!(anchor.quote.contains("QuarterNeedle"));
    let before = vectors::status(&f.s).unwrap()["vectors"].clone();
    let p = plan(&f.s, Some(&[id]), "update").unwrap().0;
    assert_eq!(p["requests"], 0);
    assert_eq!(p["cached"], 1);
    assert_eq!(vectors::status(&f.s).unwrap()["vectors"], before);
}
#[test]
fn request_budget_checkpoints_resume_after_restart_without_partial_activation() {
    let mut f = F::new();
    let id = f.add("resume.txt", paragraphs(6).as_bytes());
    f.config(|c| {
        c.max_requests = 1;
        c.batch_size = 2;
    });
    let p = f.execute(&[id.clone()], "update", |_| vec![1., 0.]);
    assert_eq!(p["requests"], 1);
    assert_eq!(p["uniquePendingSamples"], 2);
    assert_eq!(p["coverage"]["partial"], true);
    assert_eq!(
        f.s.semantic_ready(&f.s.semantic_config().unwrap()).unwrap(),
        0
    );
    assert_eq!(vectors::status(&f.s).unwrap()["vectors"], 2);
    let root = f.s.root.clone();
    drop(f.s);
    f.s = Store::open(&root).unwrap();
    assert_eq!(
        f.s.semantic_batch_status().unwrap()["lastRun"]["state"],
        "interrupted"
    );
    assert_eq!(vectors::status(&f.s).unwrap()["vectors"], 2);
    f.execute(&[id.clone()], "update", |_| vec![1., 0.]);
    assert_eq!(
        f.s.semantic_ready(&f.s.semantic_config().unwrap()).unwrap(),
        0
    );
    f.execute(&[id.clone()], "update", |_| vec![1., 0.]);
    assert_eq!(
        f.s.semantic_ready(&f.s.semantic_config().unwrap()).unwrap(),
        1
    );
    let records = f.s.semantic_batch_status().unwrap();
    assert_eq!(records["completeRecords"], 1);
    assert_eq!(records["recentRuns"].as_array().unwrap().len(), 3);
}
#[test]
fn force_rebuild_cancel_retains_old_vectors_and_staged_work_resumes() {
    let mut f = F::new();
    let id = f.add("force.txt", paragraphs(6).as_bytes());
    f.execute(&[id.clone()], "update", |_| vec![1., 0.]);
    f.config(|c| {
        c.max_requests = 1;
        c.batch_size = 2;
    });
    let (p, works, c) = plan(&f.s, Some(&[id.clone()]), "rebuild").unwrap();
    let g = f.start(&p, &c);
    let mut w = works[0].clone();
    let inputs = w.inputs();
    assert_eq!(inputs.len(), 2);
    f.s.semantic_reserve_batch(&w, &c, g, &inputs).unwrap();
    assert!(f
        .s
        .semantic_checkpoint(&w, &c, g, &inputs, &vec![vec![0., 1.]; 2])
        .unwrap());
    w.accept(&inputs, &vec![vec![0., 1.]; 2]).unwrap();
    assert_eq!(f.s.semantic_rank(&c, &[1., 0.]).unwrap().len(), 1);
    assert_eq!(f.s.semantic_rank(&c, &[0., 1.]).unwrap().len(), 0);
    f.s.conn.execute_batch("UPDATE semantic.control SET generation=generation+1,state='cancelled';UPDATE semantic.runs SET state='cancelled' WHERE state='running';").unwrap();
    assert!(!f
        .s
        .semantic_checkpoint(&w, &c, g, &inputs, &vec![vec![1., 0.]; 2])
        .unwrap());
    let root = f.s.root.clone();
    drop(f.s);
    f.s = Store::open(&root).unwrap();
    let (_, works, _) = plan(&f.s, Some(&[id.clone()]), "update").unwrap();
    assert!(works[0].resume);
    assert!(works[0].force);
    assert_eq!(
        works[0]
            .cached_vectors
            .iter()
            .filter(|v| v.is_some())
            .count(),
        2
    );
    f.execute(&[id.clone()], "update", |_| vec![0., 1.]);
    assert_eq!(f.s.semantic_rank(&c, &[1., 0.]).unwrap().len(), 1);
    f.execute(&[id.clone()], "update", |_| vec![0., 1.]);
    assert_eq!(f.s.semantic_rank(&c, &[1., 0.]).unwrap().len(), 0);
    assert_eq!(f.s.semantic_rank(&c, &[0., 1.]).unwrap().len(), 1);
    let staged: i64 =
        f.s.conn
            .query_row("SELECT count(*) FROM semantic.staged", [], |r| r.get(0))
            .unwrap();
    assert_eq!(staged, 0);
}
#[test]
fn characters_chunks_and_actual_request_reservations_are_hard_limits() {
    let mut f = F::new();
    let id = f.add("limits.txt", paragraphs(6).as_bytes());
    f.config(|c| {
        c.max_task_characters = 500;
        c.max_task_chunks = 1;
        c.batch_size = 1;
    });
    let (p, w, c) = plan(&f.s, Some(&[id.clone()]), "update").unwrap();
    assert_eq!(p["uniquePendingSamples"], 1);
    assert!(p["budget"]["sendCharacters"].as_u64().unwrap() <= 500);
    assert_eq!(p["budget"]["estimatedTokens"], Value::Null);
    let g = f.start(&p, &c);
    let first = w[0].inputs();
    assert!(f.s.semantic_reserve_batch(&w[0], &c, g, &first).unwrap());
    assert!(f
        .s
        .semantic_reserve_batch(&w[0], &c, g, &first)
        .unwrap_err()
        .starts_with("SEMANTIC_LIMIT:"));
    let mut changed = c.clone();
    changed.batch_size = 17;
    assert!(f
        .s
        .semantic_save(&json!({"config":changed,"consent":true}))
        .is_err());
    changed = c.clone();
    changed.max_input_characters = 199;
    assert!(f
        .s
        .semantic_save(&json!({"config":changed,"consent":true}))
        .is_err());
}
#[test]
fn model_input_split_stays_inside_pdf_pages_and_cells() {
    let mut f = F::new();
    let pdf = f.add(
        "pages.pdf",
        &crate::pdf_index::fixture(&[&"firstpage ".repeat(90), &"SecondNeedle ".repeat(90)]),
    );
    let csv = f.add(
        "cells.csv",
        format!("{},{}", "left ".repeat(100), "CellNeedle ".repeat(100)).as_bytes(),
    );
    f.config(|c| c.max_input_characters = 200);
    let (_, works, _) = plan(&f.s, Some(&[pdf.clone(), csv.clone()]), "update").unwrap();
    for w in &works {
        let file = f.s.file_metadata(&w.id).unwrap();
        for sample in &w.samples {
            assert!(sample.text.chars().count() <= 200);
            let a =
                f.s.sample_anchor(&file, sample.start as i64, &sample.text)
                    .unwrap();
            assert!(matches!(
                a.target,
                anchors::Target::Pdf { .. } | anchors::Target::Sheet { .. }
            ));
        }
    }
    f.execute(&[pdf.clone(), csv.clone()], "update", |v| {
        if v.contains("SecondNeedle") || v.contains("CellNeedle") {
            vec![1., 0.]
        } else {
            vec![0., 1.]
        }
    });
    let hits =
        f.s.semantic_rank(&f.s.semantic_config().unwrap(), &[1., 0.])
            .unwrap();
    assert_eq!(hits.len(), 2);
    let p = hits.iter().find(|h| h.id == pdf).unwrap();
    assert_eq!(p.location["page"], 2);
}
#[test]
fn batch_cache_capacity_rolls_back_checkpoint_and_preserves_original_file() {
    let mut f = F::new();
    let id = f.add("capacity.txt", b"a new chunk");
    let (p, w, c) = plan(&f.s, Some(&[id.clone()]), "update").unwrap();
    let g = f.start(&p, &c);
    let space = vectors::ensure_space(&f.s.conn, &c.stamp(), 2).unwrap();
    f.s.conn
        .execute(
            "INSERT INTO semantic.embeddings VALUES('filler',?,zeroblob(?),2,1,?)",
            params![space, CACHE_BUDGET, vectors::ENCODER],
        )
        .unwrap();
    let inputs = w[0].inputs();
    assert!(f
        .s
        .semantic_checkpoint(&w[0], &c, g, &inputs, &[vec![1., 0.]])
        .unwrap_err()
        .starts_with("SEMANTIC_LIMIT:"));
    assert_eq!(vectors::status(&f.s).unwrap()["vectors"], 1);
    assert_eq!(f.s.semantic_ready(&c).unwrap(), 0);
    assert_eq!(
        fs::read(f.dir.path().join("capacity.txt")).unwrap(),
        b"a new chunk"
    );
    let plan = plan(&f.s, Some(&[id]), "update").unwrap().0;
    assert_eq!(plan["requests"], 0);
    assert_eq!(plan["coverage"]["partial"], true);
}
#[test]
fn stale_source_and_changed_model_reject_late_checkpoint() {
    let mut f = F::new();
    let id = f.add("stale.txt", b"source before request");
    let (p, w, c) = plan(&f.s, Some(&[id.clone()]), "update").unwrap();
    let g = f.start(&p, &c);
    f.config(|v| v.model = "different".into());
    assert!(!f
        .s
        .semantic_checkpoint(&w[0], &c, g, &w[0].inputs(), &[vec![1., 0.]])
        .unwrap());
    let (p, w, c) = plan(&f.s, Some(&[id.clone()]), "update").unwrap();
    let g = f.start(&p, &c);
    fs::write(
        f.dir.path().join("stale.txt"),
        b"source changed while request was pending",
    )
    .unwrap();
    assert!(!f
        .s
        .semantic_checkpoint(&w[0], &c, g, &w[0].inputs(), &[vec![1., 0.]])
        .unwrap());
    assert_eq!(vectors::status(&f.s).unwrap()["vectors"], 0);
}
#[test]
fn more_than_500_files_share_a_single_vector_without_query_truncation() {
    let mut f = F::new();
    let mut ids = vec![];
    for i in 0..505 {
        let path = f.dir.path().join(format!("shared-{i:03}.txt"));
        fs::write(&path, b"shared vector input").unwrap();
        f.s.add_file(&fsops::inspect(&path).unwrap()).unwrap();
        ids.push(
            f.s.conn
                .query_row(
                    "SELECT id FROM files WHERE path=?",
                    [path.to_string_lossy().as_ref()],
                    |r| r.get::<_, String>(0),
                )
                .unwrap(),
        );
    }
    f.drain();
    let p = f.execute(&ids, "update", |_| vec![1., 0.]);
    assert_eq!(p["requests"], 1);
    let c = f.s.semantic_config().unwrap();
    assert_eq!(f.s.semantic_ready(&c).unwrap(), 505);
    assert_eq!(f.s.semantic_rank(&c, &[1., 0.]).unwrap().len(), 505);
    let cache = f.s.embedding_cache.matrix.borrow();
    assert_eq!(cache.as_ref().unwrap().values.len(), 2);
    assert_eq!(vectors::status(&f.s).unwrap()["vectors"], 1);
}

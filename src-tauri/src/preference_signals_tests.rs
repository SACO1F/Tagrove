use super::*;
use crate::{
    fsops,
    preference_rank::{Dimension, Scope},
};
fn fixture() -> (fsops::TmpDir, Store, Value) {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let path = d.path().join("image.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([60, 70, 80]))
        .save(&path)
        .unwrap();
    s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let fid: String = s
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    let f = s.file_metadata(&fid).unwrap();
    let q = json!({"scope":"library","scene":"展馆","dimension":"overall","target":{"kind":"file","fileId":fid,"revision":f.revision,"identity":f.identity},"decision":"liked","note":"private","expectedVersion":0,"expectedScopeVersion":1});
    s.preferences_put(&q).unwrap();
    (d, s, q)
}
fn plan(s: &Store) -> Plan {
    collect(s, Scope::Library, "展馆", Dimension::Overall).unwrap()
}
fn vector() -> Value {
    let mut values = vec![0.; 512];
    values[0] = 1.;
    json!({"spaceId":crate::visual_host::SPACE,"vector":values})
}
fn index(s: &Store, q: &Value) {
    let p = crate::visual_index::prepare(s, q["target"]["fileId"].as_str().unwrap()).unwrap();
    assert!(crate::visual_index::commit(s, &p, &vector(), 1, || true).unwrap());
}
#[test]
fn missing_cache_does_not_create_and_indexed_vector_is_admitted() {
    let (_d, s, q) = fixture();
    let snap = resolve(&s, plan(&s)).unwrap();
    assert!(snap.signals[0].vector.is_none());
    assert!(!s.root.join("cache/visual/vectors.sqlite").exists());
    index(&s, &q);
    assert!(validate(&s, &snap).is_err());
    let snap = resolve(&s, plan(&s)).unwrap();
    assert_eq!(snap.signals[0].vector.as_ref().unwrap().values.len(), 512);
    assert_eq!(
        snap.signals[0].source_stamp,
        crate::visual_index::source_digest(&s, q["target"]["fileId"].as_str().unwrap()).unwrap()
    );
    validate(&s, &snap).unwrap();
}
#[test]
fn another_connection_update_clear_and_reset_invalidate() {
    let (d, s, q) = fixture();
    index(&s, &q);
    let old = plan(&s);
    let snap = resolve(&s, plan(&s)).unwrap();
    let mut other = Store::open(&d.path().join("library")).unwrap();
    let mut update = q.clone();
    update["expectedVersion"] = json!(1);
    update["decision"] = json!("unsuitable");
    other.preferences_put(&update).unwrap();
    assert!(resolve(&s, old).is_err());
    assert!(validate(&s, &snap).is_err());
    let snap = resolve(&s, plan(&s)).unwrap();
    let mut clear = update.clone();
    for key in ["decision", "note"] {
        clear.as_object_mut().unwrap().remove(key);
    }
    clear["expectedVersion"] = json!(2);
    other.preferences_clear(&clear).unwrap();
    assert!(validate(&s, &snap).is_err());
    let snap = resolve(&s, plan(&s)).unwrap();
    assert!(snap.signals.is_empty());
    other
        .preferences_reset_previewed(&json!({"scope":"library","expectedScopeVersion":1}))
        .unwrap();
    assert!(validate(&s, &snap).is_err());
}
#[test]
fn source_change_and_cache_corruption_invalidate_without_rebuilding() {
    let (_d, s, q) = fixture();
    index(&s, &q);
    let snap = resolve(&s, plan(&s)).unwrap();
    let cache = s.root.join("cache/visual/vectors.sqlite");
    {
        let c = Connection::open(&cache).unwrap();
        c.execute("UPDATE vectors SET vector=zeroblob(2048)", [])
            .unwrap();
    }
    assert!(validate(&s, &snap).is_err());
    let snap = resolve(&s, plan(&s)).unwrap();
    assert!(snap.signals[0].vector.is_none());
    let path = s
        .file_metadata(q["target"]["fileId"].as_str().unwrap())
        .unwrap()
        .path;
    image::RgbImage::new(9, 9).save(path).unwrap();
    assert!(validate(&s, &snap).is_err());
    assert!(resolve(&s, plan(&s)).unwrap().signals.is_empty());
    assert!(cache.exists());
}
fn region_fixture() -> (fsops::TmpDir, Store, Value, crate::visual_region::Prepared) {
    let (d, mut s, q) = fixture();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"区域"}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":q["target"]["fileId"],"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
    let source = crate::evidence_refs::ImageSource {
        file_id: q["target"]["fileId"].as_str().unwrap().into(),
        revision: q["target"]["revision"].as_str().unwrap().into(),
        identity: q["target"]["identity"].as_str().unwrap().into(),
    };
    let rect = crate::evidence_refs::Rect {
        x: 0.,
        y: 0.,
        width: 0.5,
        height: 1.,
    };
    let body = crate::evidence_refs::Body::Image {
        source: source.clone(),
        rect: rect.clone(),
    };
    let r = s
        .evidence_mutate(
            "evidence.create",
            &json!({"projectId":p["id"],"body":body,"note":""}),
        )
        .unwrap()["ref"]
        .clone();
    let mut region = q.clone();
    region["target"] = json!({"kind":"imageReference","referenceId":r["id"],"referenceVersion":r["version"],"body":body});
    s.preferences_put(&region).unwrap();
    let prepared = crate::visual_region::prepare(&s, &source, &rect).unwrap();
    crate::visual_region_cache::commit(&s, &prepared, &vector()).unwrap();
    (d, s, r, prepared)
}

#[test]
fn region_snapshot_binds_reference_and_crop_cache() {
    let (_d, s, r, prepared) = region_fixture();
    let snap = resolve(&s, plan(&s)).unwrap();
    assert_eq!(
        snap.signals.iter().filter(|s| s.vector.is_some()).count(),
        1
    );
    std::fs::remove_file(s.root.join("cache/visual-regions/vectors.sqlite")).unwrap();
    assert!(validate(&s, &snap).is_err());
    assert!(!s.root.join("cache/visual-regions/vectors.sqlite").exists());
    crate::visual_region_cache::commit(&s, &prepared, &vector()).unwrap();
    let snap = resolve(&s, plan(&s)).unwrap();
    s.conn
        .execute(
            "UPDATE evidence_refs SET version=version+1 WHERE id=?",
            [r["id"].as_str()],
        )
        .unwrap();
    assert!(validate(&s, &snap).is_err());
    let snap = resolve(&s, plan(&s)).unwrap();
    assert_eq!(snap.signals.len(), 1);
}

#[test]
fn region_second_pass_rechecks_original_and_cache() {
    use std::io::Write;

    let (_d, s, _, prepared) = region_fixture();
    let mut replacement = vector();
    replacement["vector"][0] = json!(0.);
    replacement["vector"][1] = json!(1.);
    let changed_cache = resolve_with(&s, plan(&s), &|| true, || {
        crate::visual_region_cache::commit(&s, &prepared, &replacement).unwrap();
    });
    assert!(changed_cache
        .err()
        .unwrap()
        .contains("核验期间来源或缓存变化"));

    let file = s.file_metadata(&prepared.source.file_id).unwrap();
    let changed_bytes = resolve_with(&s, plan(&s), &|| true, || {
        let mut bytes = std::fs::read(&file.path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        let mut handle = std::fs::OpenOptions::new()
            .write(true)
            .open(&file.path)
            .unwrap();
        let modified = handle.metadata().unwrap().modified().unwrap();
        handle.write_all(&bytes).unwrap();
        handle
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        drop(handle);
        let current = fsops::inspect(std::path::Path::new(&file.path)).unwrap();
        assert_eq!(current.revision, prepared.source.revision);
        assert_eq!(current.identity, prepared.source.identity);
    });
    assert!(changed_bytes
        .err()
        .unwrap()
        .contains("核验期间来源或缓存变化"));
}

#[test]
fn cancellation_discards_in_progress_signals_and_stops_revalidation() {
    let (_d, s, _, _) = region_fixture();
    let active = std::cell::Cell::new(true);
    let cancelled = resolve_with(&s, plan(&s), &|| active.get(), || active.set(false));
    assert!(cancelled.err().unwrap().contains("PREFERENCE_CANCELLED"));

    let snapshot = resolve(&s, plan(&s)).unwrap();
    assert!(snapshot
        .signals
        .iter()
        .any(|signal| signal.vector.is_some()));
    assert!(validate_while(&s, &snapshot, &|| false)
        .unwrap_err()
        .contains("PREFERENCE_CANCELLED"));
    validate(&s, &snapshot).unwrap();
}

#[test]
fn ranking_preflight_counts_positive_sources_and_rechecks_database() {
    let (d, mut s, _, _) = region_fixture();
    assert_eq!(plan(&s).rows.len(), 2);
    assert_eq!(plan(&s).possible_positive_sources(), 1);

    let mut requests = Vec::new();
    for (index, decision) in [(1, "liked"), (2, "unsuitable")] {
        let name = format!("positive-{index}.png");
        let path = d.path().join(&name);
        image::RgbImage::from_pixel(8, 8, image::Rgb([index, 30, 90]))
            .save(&path)
            .unwrap();
        s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let id: String = s
            .conn
            .query_row("SELECT id FROM files WHERE name=?", [name], |r| r.get(0))
            .unwrap();
        let file = s.file_metadata(&id).unwrap();
        let q = json!({
            "scope":"library","scene":"展馆","dimension":"overall",
            "target":{"kind":"file","fileId":id,"revision":file.revision,"identity":file.identity},
            "decision":decision,"note":"","expectedVersion":0,"expectedScopeVersion":1
        });
        s.preferences_put(&q).unwrap();
        requests.push(q);
    }

    let result = resolve_for_ranking_while(&s, plan(&s), &|| true).unwrap();
    let RankingSignals::InsufficientSources(fallback) = &result else {
        panic!("A negative third source cannot satisfy the positive floor");
    };
    assert_eq!(fallback.possible_positive_sources(), 2);
    result.validate_while(&s, &|| true).unwrap();
    assert!(result
        .validate_while(&s, &|| false)
        .unwrap_err()
        .starts_with("PREFERENCE_CANCELLED"));
    let old_plan = plan(&s);
    let mut second_connection = Store::open(&s.root).unwrap();
    let mut update = requests.pop().unwrap();
    update["decision"] = json!("liked");
    update["expectedVersion"] = json!(1);
    second_connection.preferences_put(&update).unwrap();
    assert!(result
        .validate_while(&s, &|| true)
        .unwrap_err()
        .starts_with("PREFERENCE_STALE"));
    assert!(resolve_for_ranking_while(&s, old_plan, &|| true)
        .err()
        .unwrap()
        .starts_with("PREFERENCE_STALE"));

    let eligible = plan(&s);
    assert_eq!(
        eligible.possible_positive_sources(),
        rank::MIN_POSITIVE_SOURCES
    );
    let RankingSignals::Resolved(snapshot) =
        resolve_for_ranking_while(&s, eligible, &|| true).unwrap()
    else {
        panic!("The source floor requires actual vector resolution");
    };
    assert_eq!(snapshot.signals.len(), 4);
    assert_eq!(
        snapshot
            .signals
            .iter()
            .filter(|signal| signal.vector.is_some())
            .count(),
        1
    );
    let candidates = ["first", "second"].map(|id| rank::Candidate {
        id: id.into(),
        pinned: false,
        vector: None,
    });
    let ranked = rank::rank(
        true,
        rank::Mode::Continue,
        &snapshot.context,
        &rank::Space {
            id: crate::visual_host::SPACE.into(),
            dimensions: 512,
        },
        &candidates,
        &snapshot.signals,
    )
    .unwrap();
    assert_eq!(ranked.reason, Some(rank::Reason::InsufficientSources));
    assert_eq!(ranked.ids, ["first", "second"]);
}

#[test]
fn precise_context_and_library_identity_are_enforced() {
    let (d, s, _) = fixture();
    assert!(collect(&s, Scope::Library, "其他场景", Dimension::Overall)
        .unwrap()
        .rows
        .is_empty());
    assert!(collect(&s, Scope::Library, "展馆", Dimension::Materials)
        .unwrap()
        .rows
        .is_empty());
    assert!(collect(
        &s,
        Scope::Project("missing".into()),
        "展馆",
        Dimension::Overall
    )
    .is_err());
    let other = Store::open(&d.path().join("other")).unwrap();
    assert!(resolve(&other, plan(&s)).is_err());
}
#[test]
fn selected_window_is_bounded_and_reports_omissions() {
    let (_d, s, q) = fixture();
    for i in 0..51 {
        let mut target = q["target"].clone();
        target["revision"] = json!(format!("historical-{i}"));
        let target: Target = serde_json::from_value(target).unwrap();
        let raw = serde_json::to_string(&target).unwrap();
        s.conn.execute("INSERT INTO preference_feedback VALUES('library','展馆','overall',?,'liked','',1,1,?)",params![raw,i+1]).unwrap();
    }
    let p = plan(&s);
    assert_eq!(p.rows.len(), 50);
    assert_eq!(p.omitted, 2);
    let snap = resolve(&s, p).unwrap();
    assert_eq!(snap.omitted, 2);
    assert!(snap.signals.len() <= 50);
}

#[test]
fn project_membership_archive_and_cache_clear_invalidate_snapshots() {
    let (_d, mut s, q) = fixture();
    let p = s
        .projects_mutate("projects.create", &json!({"name":"项目"}))
        .unwrap()["project"]
        .clone();
    s.projects_mutate("projects.members.put",&json!({"projectId":p["id"],"fileId":q["target"]["fileId"],"expectedVersion":p["version"],"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
    let mut scoped = q.clone();
    scoped["scope"] = json!("project");
    scoped["projectId"] = p["id"].clone();
    scoped["decision"] = json!("unsuitable");
    s.preferences_put(&scoped).unwrap();
    index(&s, &q);
    let scope = Scope::Project(p["id"].as_str().unwrap().into());
    let snap = resolve(
        &s,
        collect(&s, scope.clone(), "展馆", Dimension::Overall).unwrap(),
    )
    .unwrap();
    assert_eq!(snap.signals[0].decision, rank::Decision::Unsuitable);
    assert_eq!(
        resolve(&s, plan(&s)).unwrap().signals[0].decision,
        rank::Decision::Liked
    );
    std::fs::remove_file(s.root.join("cache/visual/vectors.sqlite")).unwrap();
    assert!(validate(&s, &snap).is_err());
    assert!(!s.root.join("cache/visual/vectors.sqlite").exists());
    let snap = resolve(
        &s,
        collect(&s, scope.clone(), "展馆", Dimension::Overall).unwrap(),
    )
    .unwrap();
    s.conn
        .execute(
            "DELETE FROM project_files WHERE project_id=?",
            [p["id"].as_str()],
        )
        .unwrap();
    assert!(validate(&s, &snap).is_err());
    assert!(resolve(
        &s,
        collect(&s, scope.clone(), "展馆", Dimension::Overall).unwrap()
    )
    .unwrap()
    .signals
    .is_empty());
    s.conn
        .execute(
            "UPDATE projects SET state='archived' WHERE id=?",
            [p["id"].as_str()],
        )
        .unwrap();
    assert!(collect(&s, scope, "展馆", Dimension::Overall).is_err());
}

#[test]
#[ignore = "Explicit S02 warm IO benchmark with synthetic originals and 512d cache rows"]
fn signal_io_cost() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("package.json").is_file() && p.join("src-tauri/Cargo.toml").is_file())
        .unwrap();
    let output = workspace.join("qa/preferences-f02-s03-signal-cost-v1");
    assert!(!output.exists());
    std::fs::create_dir_all(&output).unwrap();
    let (d, mut s, q) = fixture();
    index(&s, &q);
    let mut records = vec![];
    for count in [1, 10, 50] {
        let current: i64 = s
            .conn
            .query_row("SELECT count(*) FROM preference_feedback", [], |r| r.get(0))
            .unwrap();
        for i in current..count {
            let path = d.path().join(format!("cost-{i}.png"));
            image::RgbImage::from_pixel(64, 64, image::Rgb([i as u8, 80, 90]))
                .save(&path)
                .unwrap();
            s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
                .unwrap();
            let fid: String = s
                .conn
                .query_row(
                    "SELECT id FROM files WHERE name=?",
                    [format!("cost-{i}.png")],
                    |r| r.get(0),
                )
                .unwrap();
            let f = s.file_metadata(&fid).unwrap();
            let mut request = q.clone();
            request["target"] =
                json!({"kind":"file","fileId":fid,"revision":f.revision,"identity":f.identity});
            s.preferences_put(&request).unwrap();
            index(&s, &request);
        }
        let mut collection = vec![];
        let mut resolution = vec![];
        let mut validation = vec![];
        for _ in 0..10 {
            let start = std::time::Instant::now();
            let p = plan(&s);
            collection.push(start.elapsed().as_micros() as u64);
            let start = std::time::Instant::now();
            let snap = resolve(&s, p).unwrap();
            resolution.push(start.elapsed().as_micros() as u64);
            assert_eq!(snap.signals.len(), count as usize);
            assert!(snap
                .signals
                .iter()
                .all(|s| s.vector.as_ref().unwrap().values.len() == 512));
            let start = std::time::Instant::now();
            validate(&s, &snap).unwrap();
            validation.push(start.elapsed().as_micros() as u64);
        }
        collection.sort();
        resolution.sort();
        validation.sort();
        records.push(json!({"targets":count,"collectMedianUs":collection[5],"resolveMedianUs":resolution[5],"validateMedianUs":validation[5],"sampleCount":10}));
    }
    std::fs::write(output.join("report.json"),serde_json::to_vec_pretty(&json!({"kind":"warm synthetic whole-image signal IO","originals":"8x8 initial and 64x64 PNGs","vectors":"synthetic normalized 512d via production commit; no model","regionCropBenchmarked":false,"memoryPeakMeasured":false,"records":records})).unwrap()).unwrap();
}

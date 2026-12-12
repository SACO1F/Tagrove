use super::*;
fn fixture() -> (fsops::TmpDir, Store, FileRecord) {
    let d = fsops::TmpDir::new();
    let mut s = Store::open(&d.path().join("library")).unwrap();
    let p = d.path().join("text.png");
    image::RgbImage::new(200, 100).save(&p).unwrap();
    s.add_file_with_ai(&fsops::inspect(&p).unwrap(), false)
        .unwrap();
    let fid: String = s
        .conn
        .query_row("SELECT id FROM files", [], |r| r.get(0))
        .unwrap();
    let f = s.file(&fid).unwrap();
    s.search_control("enable").unwrap();
    (d, s, f)
}
fn save(s: &Store, f: &FileRecord, text: &str, score: f64) -> String {
    let id = id();
    let geometry = Geometry {
        raw_width: 200,
        raw_height: 100,
        oriented_width: 200,
        oriented_height: 100,
        input_width: 200,
        input_height: 100,
        orientation: 1,
    };
    let output = Output {
        kind: "recognized".into(),
        engine: "RapidOCR".into(),
        engine_version: "3.10.0".into(),
        runtime_version: "1.31.0".into(),
        width: 200,
        height: 100,
        lines: if text.is_empty() {
            vec![]
        } else {
            vec![worker_protocol::Line {
                text: text.into(),
                score,
                points: [[20.0, 10.0], [180.0, 10.0], [180.0, 70.0], [20.0, 70.0]],
            }]
        },
    };
    let bytes = serde_json::to_string(&Envelope {
        format: 2,
        output,
        geometry: Some(geometry),
    })
    .unwrap();
    let c = database(&s.root).unwrap();
    c.execute(
        "INSERT INTO jobs VALUES(?,?,?,?,10,'succeeded','',?,1,1)",
        params![id, f.id, f.revision, f.identity, bytes],
    )
    .unwrap();
    id
}
#[test]
fn all_exif_inverse_points_and_dimension_swaps_match_golden() {
    let expected = [
        (0.2, 0.3),
        (0.8, 0.3),
        (0.8, 0.7),
        (0.2, 0.7),
        (0.3, 0.2),
        (0.3, 0.8),
        (0.7, 0.8),
        (0.7, 0.2),
    ];
    for o in 1..=8 {
        let swapped = o >= 5;
        let g = Geometry {
            raw_width: 200,
            raw_height: 100,
            oriented_width: if swapped { 100 } else { 200 },
            oriented_height: if swapped { 200 } else { 100 },
            input_width: 100,
            input_height: 50,
            orientation: o,
        };
        g.check(100, 50).unwrap();
        let p = g.raw_point(0.2, 0.3);
        assert!((p.0 - expected[o as usize - 1].0).abs() < 1e-10);
        assert!((p.1 - expected[o as usize - 1].1).abs() < 1e-10);
        assert!(g.check(101, 50).is_err());
    }
}
#[test]
fn image_ocr_is_searchable_with_explicit_confidence_and_forgery_guard() {
    let (_d, s, f) = fixture();
    save(&s, &f, "雨棚入口 LOCAL42", 0.62);
    assert_eq!(project_pending(&s).unwrap(), 1);
    let q = Query {
        text: "LOCAL42".into(),
        search_mode: "content".into(),
        ..Default::default()
    };
    let hits = s.query(&q).unwrap();
    assert_eq!(hits["total"], 1);
    let line = &hits["files"][0]["contentMatch"]["ocr"];
    assert_eq!(line["lowConfidence"], true);
    assert_eq!(line["rect"]["x"], 0.1);
    assert_eq!(
        resolve(&s, &line["token"]).unwrap()["text"],
        "雨棚入口 LOCAL42"
    );
    for key in ["revision", "capability", "bodyHash", "jobId"] {
        let mut token = line["token"].clone();
        token[key] = json!("forged");
        assert!(resolve(&s, &token).is_err());
    }
    let mut token = line["token"].clone();
    token["line"] = json!(99);
    assert!(resolve(&s, &token).is_err());
    assert_eq!(s.file(&f.id).unwrap().tags.len(), f.tags.len());
}
#[test]
fn cleared_jobs_invalidate_sql_hits_and_remove_projected_plaintext() {
    let (_d, s, f) = fixture();
    save(&s, &f, "CLEARONLY42", 0.99);
    project_pending(&s).unwrap();
    let d = doc(&s, &f.id).unwrap();
    let token = d["lines"][0]["token"].clone();
    control(&s.root, "clear", None).unwrap();
    let q = Query {
        text: "CLEARONLY42".into(),
        search_mode: "content".into(),
        ..Default::default()
    };
    assert_eq!(s.query(&q).unwrap()["total"], 0);
    assert!(resolve(&s, &token).is_err());
    project_pending(&s).unwrap();
    assert_eq!(
        s.conn
            .query_row(
                "SELECT count(*) FROM search.docs WHERE encoding LIKE 'ocr:%'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
}
#[test]
fn changed_original_and_model_epoch_do_not_resolve_old_region() {
    let (_d, mut s, f) = fixture();
    save(&s, &f, "STALE42", 0.9);
    project_pending(&s).unwrap();
    let token = doc(&s, &f.id).unwrap()["lines"][0]["token"].clone();
    fs::write(&f.path, b"changed image").unwrap();
    assert!(resolve(&s, &token).is_err());
    s.refresh_metadata(&f.id).unwrap();
    let q = Query {
        text: "STALE42".into(),
        search_mode: "content".into(),
        ..Default::default()
    };
    assert_eq!(s.query(&q).unwrap()["total"], 0);
}
#[test]
fn index_rebuild_reuses_valid_ocr_without_new_inference_and_blank_is_explicit() {
    let (_d, s, f) = fixture();
    let jid = save(&s, &f, "REBUILD42", 0.9);
    project_pending(&s).unwrap();
    s.search_control("clear").unwrap();
    assert!(doc(&s, &f.id).is_ok());
    s.search_control("enable").unwrap();
    project_pending(&s).unwrap();
    assert_eq!(doc(&s, &f.id).unwrap()["jobId"], jid);
    assert_eq!(
        s.query(&Query {
            text: "REBUILD42".into(),
            search_mode: "content".into(),
            ..Default::default()
        })
        .unwrap()["total"],
        1
    );
    let (_d, s, f) = fixture();
    save(&s, &f, "", 0.9);
    assert_eq!(doc(&s, &f.id).unwrap()["empty"], true);
    project_pending(&s).unwrap();
    assert_eq!(
        s.query(&Query {
            text: "nothing".into(),
            search_mode: "content".into(),
            ..Default::default()
        })
        .unwrap()["total"],
        0
    );
}
#[test]
fn malformed_geometry_and_projection_version_are_rejected() {
    let (_d, s, f) = fixture();
    let jid = save(&s, &f, "BAD42", 0.9);
    let c = database(&s.root).unwrap();
    let bytes: String = c
        .query_row("SELECT output FROM jobs WHERE id=?", [&jid], |r| r.get(0))
        .unwrap();
    let mut v: Value = serde_json::from_str(&bytes).unwrap();
    v["geometry"]["inputWidth"] = json!(999);
    c.execute(
        "UPDATE jobs SET output=? WHERE id=?",
        params![v.to_string(), jid],
    )
    .unwrap();
    assert!(doc(&s, &f.id).is_err());
    c.execute("UPDATE meta SET value='1' WHERE key='projection'", [])
        .unwrap();
    status(&s.root).unwrap();
    assert!(doc(&s, &f.id).is_err());
}
#[test]
#[ignore = "Explicit synthetic 30-image corpus and approved runtime under repository qa"]
fn real_ocr_corpus() {
    let manifest_path = PathBuf::from(
        std::env::var_os("SHIQIAN_OCR_CORPUS").expect("explicit synthetic corpus required"),
    )
    .canonicalize()
    .unwrap();
    let runtime_root = PathBuf::from(
        std::env::var_os("SHIQIAN_OCR_LIBRARY")
            .expect("explicit approved runtime library required"),
    )
    .canonicalize()
    .unwrap();
    let qa = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find_map(|p| {
            let qa = p.join("qa/ocr-text");
            qa.is_dir().then_some(qa)
        })
        .unwrap()
        .canonicalize()
        .unwrap();
    assert!(manifest_path.starts_with(&qa));
    assert!(runtime_root.starts_with(qa.parent().unwrap()));
    verify(&runtime_root).unwrap();
    let manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    assert_eq!(manifest["cases"].as_array().unwrap().len(), 30);
    let output = qa.join(format!("corpus-run-{}", id()));
    fs::create_dir(&output).unwrap();
    let mut s = Store::open(&output.join("library")).unwrap();
    s.search_control("enable").unwrap();
    let temp = output.join("tmp");
    fs::create_dir(&temp).unwrap();
    let mut rows = vec![];
    fn iou(a: &Value, b: &Value) -> f64 {
        let n = |v: &Value, k: &str| v[k].as_f64().unwrap();
        let x = n(a, "x").max(n(b, "x"));
        let y = n(a, "y").max(n(b, "y"));
        let right = (n(a, "x") + n(a, "width")).min(n(b, "x") + n(b, "width"));
        let bottom = (n(a, "y") + n(a, "height")).min(n(b, "y") + n(b, "height"));
        let intersection = (right - x).max(0.0) * (bottom - y).max(0.0);
        intersection
            / (n(a, "width") * n(a, "height") + n(b, "width") * n(b, "height") - intersection)
                .max(1e-12)
    }
    for case in manifest["cases"].as_array().unwrap() {
        let path = manifest_path
            .parent()
            .unwrap()
            .join(case["file"].as_str().unwrap());
        assert_eq!(
            hash(&fs::read(&path).unwrap()),
            case["sha256"].as_str().unwrap()
        );
        s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let fid: String = s
            .conn
            .query_row(
                "SELECT id FROM files WHERE name=?",
                [path.file_name().unwrap().to_string_lossy().as_ref()],
                |r| r.get(0),
            )
            .unwrap();
        let f = s.file_metadata(&fid).unwrap();
        let jid = id();
        let job = Job {
            id: jid.clone(),
            fid: fid.clone(),
            revision: f.revision.clone(),
            identity: f.identity.clone(),
            generation: 1,
        };
        let start = std::time::Instant::now();
        let result = (|| -> Result<Value> {
            let prepared = image(&s, &job)?;
            let req = Request {
                protocol: 1,
                id: jid.clone(),
                generation: 1,
                op: "recognize".into(),
                image_png: Some(prepared.png),
            };
            let recognized = worker_protocol::run(
                &cap_path(&runtime_root),
                &temp,
                &req,
                Duration::from_secs(60),
                || true,
            )?;
            prepared
                .geometry
                .check(recognized.width, recognized.height)?;
            let bytes = serde_json::to_string(&Envelope {
                format: 2,
                output: recognized,
                geometry: Some(prepared.geometry),
            })
            .unwrap();
            let c = database(&s.root)?;
            c.execute(
                "INSERT INTO jobs VALUES(?,?,?,?,1,'succeeded','',?,1,1)",
                params![jid, fid, f.revision, f.identity, bytes],
            )
            .map_err(sql_err)?;
            project_pending(&s)?;
            doc(&s, &fid)
        })();
        let mut row = json!({"id":case["id"],"file":case["file"],"category":case["category"],"expected":case["expected"],"phrase":case["phrase"],"elapsedMs":start.elapsed().as_millis(),"passed":false});
        match result {
            Err(e) => {
                row["error"] = json!(e);
                row["passed"] = json!(case["expected"] == "error");
            }
            Ok(d) => {
                row["lineCount"] = json!(d["lines"].as_array().unwrap().len());
                row["recognizedText"] = json!(d["lines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| l["text"].as_str().unwrap())
                    .collect::<Vec<_>>()
                    .join("\n"));
                if case["expected"] == "blank" {
                    row["passed"] = d["empty"].clone();
                } else {
                    let phrase = case["phrase"].as_str().unwrap();
                    let hits = s
                        .query(&Query {
                            text: phrase.into(),
                            search_mode: "content".into(),
                            ..Default::default()
                        })
                        .unwrap();
                    let hit = hits["files"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|f| f["id"] == fid);
                    if let Some(hit) = hit {
                        if let Some(line) = hit["contentMatch"].get("ocr") {
                            let checked = resolve(&s, &line["token"]).unwrap();
                            let oriented = iou(&checked["rect"], &case["orientedRect"]);
                            let raw = iou(&checked["rawRect"], &case["rawRect"]);
                            row["orientedIou"] = json!(oriented);
                            row["rawIou"] = json!(raw);
                            row["confidence"] = checked["confidence"].clone();
                            row["token"] = checked["token"].clone();
                            row["passed"] = json!(oriented >= 0.25 && raw >= 0.25);
                        }
                    }
                }
            }
        }
        eprintln!("OCR case {}: {}", case["id"], row["passed"]);
        rows.push(row);
    }
    let passed = rows.iter().filter(|v| v["passed"] == true).count();
    let report = json!({"cases":rows,"passed":passed,"total":30,"library":s.root,"corpusManifest":manifest_path,"corpusManifestSha256":hash(&fs::read(&manifest_path).unwrap()),"runtimeFingerprint":APPROVED.trim(),"remoteModelRequests":0,"source":"synthetic independently labeled Pillow masks"});
    fs::write(
        output.join("result.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    fs::write(
        qa.join("corpus-result.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    assert_eq!(
        passed,
        30,
        "per-case results preserved at {}",
        output.display()
    );
}

#[test]
fn idle_ocr_projection_does_not_invalidate_stable_search_sessions() {
    let (_d, s, _f) = fixture();
    let writer = crate::search::writer(&s.root).unwrap();
    let before = crate::retrieval::data_stamp(&s).unwrap();
    for _ in 0..3 {
        assert_eq!(project_pending(&writer).unwrap(), 0);
    }
    assert_eq!(crate::retrieval::data_stamp(&s).unwrap(), before);
}

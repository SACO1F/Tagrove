//! Explicit resource diagnostic. Uses isolated synthetic originals, never a user library.
use super::*;
use crate::evidence_refs::{Body, ImageSource, Rect};

fn timed<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let at = std::time::Instant::now();
    let value = f();
    (value, at.elapsed().as_micros() as u64)
}
fn digest_file(path: &std::path::Path) -> String {
    format!("{:x}", Sha256::digest(std::fs::read(path).unwrap()))
}
#[test]
#[ignore = "Explicit synthetic large-original and region IO diagnostic; no model"]
fn original_region_cost() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("package.json").is_file() && p.join("src-tauri/Cargo.toml").is_file())
        .unwrap();
    let output = root.join(if cfg!(debug_assertions) {
        "qa/preferences-f02-s03-original-region-cost-v2"
    } else {
        "qa/preferences-f02-s03-original-region-release-v2"
    });
    assert!(!output.exists(), "Use a new evidence version");
    std::fs::create_dir_all(&output).unwrap();
    let mut records = vec![];
    for (width, height) in [(64, 64), (1600, 1200)] {
        for region in [false, true] {
            let tmp = crate::fsops::TmpDir::new();
            let mut s = Store::open(&tmp.path().join("library")).unwrap();
            let path = tmp.path().join("noise.png");
            let mut seed = 20261109u32;
            let image = image::RgbImage::from_fn(width, height, |_, _| {
                let mut next = || {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed as u8
                };
                image::Rgb([next(), next(), next()])
            });
            image.save(&path).unwrap();
            drop(image);
            s.add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
                .unwrap();
            let id: String = s
                .conn
                .query_row("SELECT id FROM files", [], |r| r.get(0))
                .unwrap();
            let file = s.file_metadata(&id).unwrap();
            let source = ImageSource {
                file_id: id.clone(),
                revision: file.revision.clone(),
                identity: file.identity.clone(),
            };
            let rect = Rect {
                x: 0.25,
                y: 0.25,
                width: 0.5,
                height: 0.5,
            };
            let mut values = vec![0.; 512];
            values[0] = 1.;
            let vector = json!({"spaceId":crate::visual_host::SPACE,"vector":values});
            let (target, cache) = if region {
                let project = s
                    .projects_mutate("projects.create", &json!({"name":"resource fixture"}))
                    .unwrap()["project"]
                    .clone();
                s.projects_mutate("projects.members.put", &json!({"projectId":project["id"],"fileId":id,"expectedVersion":project["version"],"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
                let body = Body::Image {
                    source: source.clone(),
                    rect: rect.clone(),
                };
                let reference = s
                    .evidence_mutate(
                        "evidence.create",
                        &json!({"projectId":project["id"],"body":body,"note":""}),
                    )
                    .unwrap()["ref"]
                    .clone();
                let prepared = crate::visual_region::prepare(&s, &source, &rect).unwrap();
                crate::visual_region_cache::commit(&s, &prepared, &vector).unwrap();
                (
                    json!({"kind":"imageReference","referenceId":reference["id"],"referenceVersion":reference["version"],"body":body}),
                    s.root.join("cache/visual-regions/vectors.sqlite"),
                )
            } else {
                let prepared = crate::visual_index::prepare(&s, &id).unwrap();
                crate::visual_index::commit(&s, &prepared, &vector, 1, || true).unwrap();
                (
                    json!({"kind":"file","fileId":id,"revision":file.revision,"identity":file.identity}),
                    s.root.join("cache/visual/vectors.sqlite"),
                )
            };
            s.preferences_put(&json!({"scope":"library","scene":"resource diagnostic","dimension":"overall","target":target,"decision":"liked","note":"","expectedVersion":0,"expectedScopeVersion":1})).unwrap();
            let cache_before = digest_file(&cache);
            let changes = s.conn.total_changes();
            let mut samples = vec![];
            let mut crop_bytes = None;
            for _ in 0..3 {
                let (_, source_us) = timed(|| crate::visual_index::source_digest(&s, &id).unwrap());
                let (prepare_us, vector_us) = if region {
                    let (p, prepare_us) =
                        timed(|| crate::visual_region::prepare(&s, &source, &rect).unwrap());
                    crop_bytes = Some(p.png.len());
                    let (v, vector_us) =
                        timed(|| PreferenceCrop::from_prepared(&p).read(&s).unwrap());
                    assert!(v.is_some());
                    (Some(prepare_us), vector_us)
                } else {
                    let (v, vector_us) =
                        timed(|| crate::visual_index::preference_vector(&s, &id).unwrap());
                    assert!(v.1.is_some());
                    (None, vector_us)
                };
                let start = std::time::Instant::now();
                let (plan, collect_us) = timed(|| {
                    collect(
                        &s,
                        rank::Scope::Library,
                        "resource diagnostic",
                        rank::Dimension::Overall,
                    )
                    .unwrap()
                });
                let (snapshot, resolve_us) = timed(|| resolve(&s, plan).unwrap());
                assert_eq!(snapshot.signals.len(), 1);
                assert!(snapshot.signals[0].vector.is_some());
                assert!(snapshot.skipped.is_empty());
                let (_, validate_us) = timed(|| validate(&s, &snapshot).unwrap());
                samples.push(json!({"sourceReadHashUs":source_us,"regionPrepareUs":prepare_us,"verifiedVectorReadUs":vector_us,"collectUs":collect_us,"resolveUs":resolve_us,"validateUs":validate_us,"collectResolveValidateUs":start.elapsed().as_micros() as u64}));
            }
            assert_eq!(s.conn.total_changes(), changes);
            assert_eq!(digest_file(&cache), cache_before);
            records.push(json!({"kind":if region {"region"}else{"whole"},"width":width,"height":height,"originalBytes":std::fs::metadata(&file.path).unwrap().len(),"originalSha256":digest_file(std::path::Path::new(&file.path)),"cropPngBytes":crop_bytes,"targets":1,"sampleCount":3,"samples":samples,"mainDbWrites":0,"cacheContentChanged":false}));
        }
    }
    std::fs::write(output.join("report.json"),serde_json::to_vec_pretty(&json!({"kind":"synthetic-original-region-resource-diagnostic","debugAssertions":cfg!(debug_assertions),"modelExecuted":false,"vectors":"synthetic normalized 512d; no relevance evidence","cacheState":"warm after fixture preparation; not OS cold","memoryPeakMeasured":false,"records":records})).unwrap()).unwrap();
}

fn add_scale_original(
    store: &mut Store,
    dir: &std::path::Path,
    width: u32,
    height: u32,
    index: u32,
) -> (ImageSource, Value) {
    let name = format!("scale-{index}.png");
    let path = dir.join(&name);
    let mut seed = 20261109 + index;
    image::RgbImage::from_fn(width, height, |_, _| {
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as u8
        };
        image::Rgb([next(), next(), next()])
    })
    .save(&path)
    .unwrap();
    store
        .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
        .unwrap();
    let id: String = store
        .conn
        .query_row("SELECT id FROM files WHERE name=?", [name], |row| {
            row.get(0)
        })
        .unwrap();
    let file = store.file_metadata(&id).unwrap();
    let path = std::path::Path::new(&file.path);
    (
        ImageSource {
            file_id: id,
            revision: file.revision,
            identity: file.identity,
        },
        json!({"bytes":std::fs::metadata(path).unwrap().len(),"sha256":digest_file(path)}),
    )
}

#[test]
#[ignore = "Explicit release-only multi-target preference resource diagnostic"]
fn multi_target_cost() {
    use std::{cell::Cell, collections::BTreeSet, time::Instant};

    assert!(!cfg!(debug_assertions), "Run with cargo test --release");
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("package.json").is_file() && p.join("src-tauri/Cargo.toml").is_file())
        .unwrap();
    let output = root.join("qa/preferences-f02-s03-positive-preflight-release-v1");
    assert!(!output.exists(), "Use a new evidence version");
    std::fs::create_dir_all(&output).unwrap();
    let mut values = vec![0.; 512];
    values[0] = 1.;
    let vector = json!({"spaceId":crate::visual_host::SPACE,"vector":values});
    let mut records = vec![];
    for (width, height, counts) in [(512, 384, &[1, 10, 50][..]), (1600, 1200, &[1, 10][..])] {
        for (kind, regional, shared) in [
            ("whole-independent", false, false),
            ("region-independent", true, false),
            ("region-shared", true, true),
        ] {
            let tmp = crate::fsops::TmpDir::new();
            let mut store = Store::open(&tmp.path().join("library")).unwrap();
            let project = if regional {
                store
                    .projects_mutate("projects.create", &json!({"name":"scale fixture"}))
                    .unwrap()["project"]["id"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            } else {
                String::new()
            };
            let cache = store.root.join(if regional {
                "cache/visual-regions/vectors.sqlite"
            } else {
                "cache/visual/vectors.sqlite"
            });
            let mut sources = Vec::new();
            let mut originals = Vec::new();
            let mut crop_bytes = Vec::new();
            let mut added = 0;
            for &count in counts {
                for i in added..count {
                    if !shared || i == 0 {
                        let (source, original) =
                            add_scale_original(&mut store, tmp.path(), width, height, i);
                        if regional {
                            let version: i64 = store
                                .conn
                                .query_row(
                                    "SELECT version FROM projects WHERE id=?",
                                    [&project],
                                    |r| r.get(0),
                                )
                                .unwrap();
                            store.projects_mutate("projects.members.put", &json!({"projectId":project,"fileId":source.file_id,"expectedVersion":version,"expectedMemberVersion":0,"intent":"","state":"reference"})).unwrap();
                        }
                        sources.push(source);
                        originals.push(original);
                    }
                    let source = sources.last().unwrap();
                    let target = if regional {
                        let rect = Rect {
                            x: f64::from(i % 10) / 32.,
                            y: f64::from(i / 10) / 16.,
                            width: 0.5,
                            height: 0.5,
                        };
                        let body = Body::Image {
                            source: source.clone(),
                            rect: rect.clone(),
                        };
                        let r = store
                            .evidence_mutate(
                                "evidence.create",
                                &json!({"projectId":project,"body":body,"note":""}),
                            )
                            .unwrap();
                        let prepared =
                            crate::visual_region::prepare(&store, source, &rect).unwrap();
                        crop_bytes.push(prepared.png.len());
                        crate::visual_region_cache::commit(&store, &prepared, &vector).unwrap();
                        json!({"kind":"imageReference","referenceId":r["ref"]["id"],"referenceVersion":r["ref"]["version"],"body":body})
                    } else {
                        let prepared =
                            crate::visual_index::prepare(&store, &source.file_id).unwrap();
                        assert!(
                            crate::visual_index::commit(&store, &prepared, &vector, 1, || true)
                                .unwrap()
                        );
                        json!({"kind":"file","fileId":source.file_id,"revision":source.revision,"identity":source.identity})
                    };
                    store.preferences_put(&json!({"scope":"library","scene":"scale diagnostic","dimension":"overall","target":target,"decision":"liked","note":"","expectedVersion":0,"expectedScopeVersion":1})).unwrap();
                }
                added = count;
                let cache_before = digest_file(&cache);
                let changes = store.conn.total_changes();
                let mut samples = Vec::new();
                let collect_plan = || {
                    collect(
                        &store,
                        rank::Scope::Library,
                        "scale diagnostic",
                        rank::Dimension::Overall,
                    )
                    .unwrap()
                };
                for _ in 0..3 {
                    let start = Instant::now();
                    let (plan, collect_us) = timed(&collect_plan);
                    let previous = Cell::new(Instant::now());
                    let max_gap_us = Cell::new(0);
                    let active = || {
                        let now = Instant::now();
                        let gap_us = now.duration_since(previous.replace(now)).as_micros() as u64;
                        max_gap_us.set(max_gap_us.get().max(gap_us));
                        true
                    };
                    let (snapshot, resolve_us) =
                        timed(|| resolve_while(&store, plan, &active).unwrap());
                    let (_, validate_us) =
                        timed(|| validate_while(&store, &snapshot, &active).unwrap());
                    let total_us = start.elapsed().as_micros() as u64;
                    assert_eq!(snapshot.signals.len(), count as usize);
                    assert_eq!(snapshot.omitted, 0);
                    assert!(snapshot.skipped.is_empty());
                    assert!(snapshot
                        .signals
                        .iter()
                        .all(|s| s.vector.as_ref().is_some_and(|v| v.values.len() == 512)));
                    let distinct_sources: BTreeSet<_> =
                        snapshot.signals.iter().map(|s| &s.source_id).collect();
                    assert_eq!(distinct_sources.len(), sources.len());
                    let preflight_us = if sources.len() < rank::MIN_POSITIVE_SOURCES {
                        let (_, elapsed) = timed(|| {
                            let outcome =
                                resolve_for_ranking_while(&store, collect_plan(), &|| true)
                                    .unwrap();
                            let RankingSignals::InsufficientSources(plan) = &outcome else {
                                panic!("Below-floor sources should use the metadata-only path");
                            };
                            assert_eq!(plan.possible_positive_sources(), sources.len());
                            outcome.validate_while(&store, &|| true).unwrap();
                        });
                        Some(elapsed)
                    } else {
                        None
                    };
                    samples.push(json!({"collectUs":collect_us,"resolveUs":resolve_us,"validateUs":validate_us,"totalUs":total_us,"maxCheckpointGapUs":max_gap_us.get(),"preflightTotalUs":preflight_us}));
                }
                assert_eq!(store.conn.total_changes(), changes);
                assert_eq!(digest_file(&cache), cache_before);
                records.push(json!({"kind":kind,"width":width,"height":height,"targets":count,"sources":sources.len(),"originals":originals,"cropPngBytes":crop_bytes,"samples":samples}));
            }
        }
    }
    std::fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&json!({"kind":"synthetic-release-preference-scale","debugAssertions":cfg!(debug_assertions),"modelExecuted":false,"cacheState":"warm after fixture preparation","memoryPeakMeasured":false,"records":records})).unwrap(),
    ).unwrap();
}

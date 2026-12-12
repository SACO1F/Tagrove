use super::*;
use serde_json::json;
use std::{cell::Cell, time::Duration};

fn fixture(count: u8) -> (crate::fsops::TmpDir, Store, rank::Context) {
    let temp = crate::fsops::TmpDir::new();
    let mut store = Store::open(&temp.path().join("library")).unwrap();
    for i in 0..count {
        let name = format!("budget-{i}.png");
        let path = temp.path().join(&name);
        image::RgbImage::from_pixel(8, 8, image::Rgb([i, 60, 90]))
            .save(&path)
            .unwrap();
        store
            .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let id: String = store
            .conn
            .query_row("SELECT id FROM files WHERE name=?", [name], |r| r.get(0))
            .unwrap();
        let f = store.file_metadata(&id).unwrap();
        store.preferences_put(&json!({"scope":"library","scene":"budget","dimension":"overall","target":{"kind":"file","fileId":id,"revision":f.revision,"identity":f.identity},"decision":"liked","note":"","expectedVersion":0,"expectedScopeVersion":1})).unwrap();
    }
    (
        temp,
        store,
        rank::Context {
            scope: rank::Scope::Library,
            scene: "budget".into(),
            dimension: rank::Dimension::Overall,
            scope_version: 1,
        },
    )
}
// Owned candidates make exact ordinary-order assertions visible in every budget case.
fn candidates() -> Vec<rank::Candidate> {
    ["first", "second"]
        .map(|id| rank::Candidate {
            id: id.into(),
            pinned: true,
            vector: None,
        })
        .to_vec()
}

#[test]
fn expired_budget_returns_exact_baseline() {
    let (_temp, store, context) = fixture(0);
    let cs = candidates();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let budget = Budget::new(Instant::now(), &|| true);
    let outcome = run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &|| true,
    )
    .unwrap();
    assert_eq!(outcome.ids, ["first", "second"]);
    assert_eq!(outcome.fallback, Some(Fallback::BudgetExpired));
    assert!(matches!(outcome.explanation, Explanation::NotEvaluated));
}

#[test]
fn deadline_is_shared_across_resolution_checks() {
    let (_temp, store, context) = fixture(3);
    let start = Instant::now();
    let time = Cell::new(start);
    let clock = || {
        let now = time.get();
        time.set(now + Duration::from_millis(100));
        now
    };
    let budget = Budget {
        deadline: start + Duration::from_millis(300),
        request_current: &|| true,
        now: &clock,
    };
    let cs = candidates();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let outcome = run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &|| true,
    )
    .unwrap();
    assert_eq!(outcome.ids, ["first", "second"]);
    assert_eq!(outcome.fallback, Some(Fallback::BudgetExpired));
}

#[test]
fn late_expiry_and_cancellation_are_rechecked_before_return() {
    for count in [0, 3] {
        let (_temp, store, context) = fixture(count);
        let start = Instant::now();
        let time = Cell::new(start);
        let clock = || time.get();
        let active = Cell::new(true);
        let current = || active.get();
        let budget = Budget {
            deadline: start + Duration::from_secs(1),
            request_current: &current,
            now: &clock,
        };
        let cs = candidates();
        let space = rank::Space {
            id: crate::visual_host::SPACE.into(),
            dimensions: 512,
        };
        let outcome = run(
            &store,
            Request {
                query_fingerprint: "test-query",
                algorithm: rank::Algorithm::Current,
                context: &context,
                space: &space,
                candidates: &cs,
            },
            &budget,
            &|| {
                time.set(budget.deadline);
                true
            },
        )
        .unwrap();
        assert_eq!(outcome.ids, ["first", "second"]);
        assert_eq!(outcome.fallback, Some(Fallback::BudgetExpired));
        assert!(run(
            &store,
            Request {
                query_fingerprint: "test-query",
                algorithm: rank::Algorithm::Current,
                context: &context,
                space: &space,
                candidates: &cs
            },
            &budget,
            &|| {
                active.set(false);
                true
            }
        )
        .err()
        .unwrap()
        .starts_with("PREFERENCE_CANCELLED"));
    }
}

#[test]
fn stale_baseline_and_cancelled_request_reject_expired_fallback() {
    let (_temp, store, context) = fixture(0);
    let cs = candidates();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let budget = Budget::new(Instant::now(), &|| true);
    assert!(run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs
        },
        &budget,
        &|| false
    )
    .err()
    .unwrap()
    .starts_with("PREFERENCE_STALE"));
    let budget = Budget::new(Instant::now(), &|| false);
    assert!(run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs
        },
        &budget,
        &|| true
    )
    .err()
    .unwrap()
    .starts_with("PREFERENCE_CANCELLED"));
}

#[test]
fn remaining_budget_preserves_ranking_fallback_and_context_errors() {
    for count in [0, 3] {
        let (_temp, store, mut context) = fixture(count);
        let cs = candidates();
        let space = rank::Space {
            id: crate::visual_host::SPACE.into(),
            dimensions: 512,
        };
        let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
        let outcome = run(
            &store,
            Request {
                query_fingerprint: "test-query",
                algorithm: rank::Algorithm::Current,
                context: &context,
                space: &space,
                candidates: &cs,
            },
            &budget,
            &|| true,
        )
        .unwrap();
        assert_eq!(
            outcome.fallback,
            Some(Fallback::Ranking(rank::Reason::InsufficientSources))
        );
        context.scope_version += 1;
        assert!(run(
            &store,
            Request {
                query_fingerprint: "test-query",
                algorithm: rank::Algorithm::Current,
                context: &context,
                space: &space,
                candidates: &cs
            },
            &budget,
            &|| true
        )
        .err()
        .unwrap()
        .starts_with("PREFERENCE_STALE"));
    }
}

fn indexed_fixture() -> (
    crate::fsops::TmpDir,
    Store,
    rank::Context,
    Vec<rank::Candidate>,
) {
    let (temp, mut store, context) = fixture(30);
    let mut rows = store
        .conn
        .prepare("SELECT id FROM files ORDER BY name")
        .unwrap();
    let ids: Vec<String> = rows
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    drop(rows);
    let mut candidates = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let file = store.file_metadata(id).unwrap();
        if i >= 3 {
            store.preferences_clear(&json!({"scope":"library","scene":"budget","dimension":"overall",
                "target":{"kind":"file","fileId":id,"revision":file.revision,"identity":file.identity},
                "expectedVersion":1,"expectedScopeVersion":1})).unwrap();
        }
        let x: f64 = match i {
            0..=2 => 1.,
            11 => -0.99,
            12 => 0.,
            _ => -0.5,
        };
        let mut values = vec![0.; 512];
        values[0] = x;
        values[1] = (1. - x * x).sqrt();
        let prepared = crate::visual_index::prepare(&store, id).unwrap();
        assert!(crate::visual_index::commit(
            &store,
            &prepared,
            &json!({"spaceId":crate::visual_host::SPACE,"vector":values}),
            1,
            || true
        )
        .unwrap());
        let (_, admitted) = crate::visual_index::preference_vector(&store, id).unwrap();
        let admitted = admitted.unwrap();
        candidates.push(rank::Candidate {
            id: id.clone(),
            pinned: i == 0,
            vector: if i == 10 {
                None
            } else {
                Some(rank::Vector {
                    space: admitted["spaceId"].as_str().unwrap().into(),
                    values: admitted["vector"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap())
                        .collect(),
                })
            },
        });
    }
    (temp, store, context, candidates)
}

#[test]
fn admitted_cache_vectors_reorder_and_pages_freeze_until_feedback_changes() {
    let (_temp, store, context, cs) = indexed_fixture();
    let baseline: Vec<_> = cs.iter().map(|c| c.id.clone()).collect();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let stamp = crate::retrieval::data_stamp(&store).unwrap();
    let cache = crate::visual_index::cache_stamp(&store.root).unwrap();
    let baseline_current = || {
        crate::retrieval::data_stamp(&store).unwrap() == stamp
            && crate::visual_index::cache_stamp(&store.root).unwrap() == cache
    };
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
    let outcome = run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &baseline_current,
    )
    .unwrap();
    assert_ne!(outcome.ids, baseline);
    let Explanation::Resolved {
        targets,
        positive_sources,
        negative_sources,
        unavailable_targets,
        omitted,
    } = &outcome.explanation
    else {
        panic!("Successful resolution must retain its feedback explanation");
    };
    assert_eq!(
        (
            *positive_sources,
            *negative_sources,
            *unavailable_targets,
            *omitted
        ),
        (3, 0, 0, 0)
    );
    assert_eq!(targets.len(), 3);
    assert!(targets.iter().all(|target| target.version == 1
        && target.decision == rank::Decision::Liked
        && !target.target_id.is_empty()
        && target
            .name
            .as_ref()
            .is_some_and(|name| name.ends_with(".png"))
        && baseline[..3].contains(&target.source_id)));
    assert_eq!(outcome.ids[0], baseline[0]);
    assert_eq!(outcome.ids[10], baseline[10]);
    for (i, id) in outcome.ids.iter().enumerate() {
        assert!(i.abs_diff(baseline.iter().position(|x| x == id).unwrap()) <= 3);
    }
    let mut pages = Vec::new();
    for offset in (0..30).step_by(7) {
        pages.extend(
            outcome
                .page(
                    &store,
                    &outcome.identity,
                    offset,
                    7,
                    &|| true,
                    &baseline_current,
                )
                .unwrap(),
        );
    }
    assert_eq!(pages, outcome.ids);
    assert!(outcome
        .page(
            &store,
            &outcome.identity,
            0,
            7,
            &|| false,
            &baseline_current
        )
        .err()
        .unwrap()
        .starts_with("PREFERENCE_CANCELLED"));
    let other = Store::open(&store.root).unwrap();
    other
        .conn
        .execute(
            "UPDATE preference_feedback SET version=version+1 WHERE decision IS NOT NULL",
            [],
        )
        .unwrap();
    // Keep the ordinary guard permissive to exercise the preference proof itself.
    assert!(outcome
        .page(&store, &outcome.identity, 7, 7, &|| true, &|| true)
        .err()
        .unwrap()
        .starts_with("PREFERENCE_STALE"));
}

#[test]
fn mutation_in_final_query_guard_is_rejected_by_preference_revalidation() {
    let (_temp, store, context, cs) = indexed_fixture();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
    let result = run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &|| {
            let other = Store::open(&store.root).unwrap();
            other
                .conn
                .execute(
                    "UPDATE preference_feedback SET version=version+1 WHERE decision IS NOT NULL",
                    [],
                )
                .unwrap();
            true
        },
    );
    assert!(result.err().unwrap().starts_with("PREFERENCE_STALE"));
}

#[test]
fn frozen_pages_reject_cleared_candidate_cache() {
    let (_temp, store, context, cs) = indexed_fixture();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let stamp = crate::retrieval::data_stamp(&store).unwrap();
    let cache = crate::visual_index::cache_stamp(&store.root).unwrap();
    let baseline_current = || {
        crate::retrieval::data_stamp(&store).unwrap() == stamp
            && crate::visual_index::cache_stamp(&store.root).unwrap() == cache
    };
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
    let outcome = run(
        &store,
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &baseline_current,
    )
    .unwrap();
    assert_eq!(
        outcome
            .page(&store, &outcome.identity, 0, 7, &|| true, &baseline_current)
            .unwrap(),
        outcome.ids[..7]
    );
    std::fs::remove_file(store.root.join("cache/visual/vectors.sqlite")).unwrap();
    assert!(outcome
        .page(&store, &outcome.identity, 7, 7, &|| true, &baseline_current)
        .err()
        .unwrap()
        .starts_with("PREFERENCE_STALE"));
}

#[test]
fn page_identity_binds_context_space_and_candidate_order() {
    let (_temp, store, context) = fixture(0);
    let cs = candidates();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let request = Request {
        query_fingerprint: "test-query",
        algorithm: rank::Algorithm::Current,
        context: &context,
        space: &space,
        candidates: &cs,
    };
    let identity = request.identity(&store);
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
    let outcome = run(&store, request, &budget, &|| true).unwrap();
    assert_eq!(identity, outcome.identity);
    assert!(matches!(
        outcome.explanation,
        Explanation::SourceUpperBound {
            positive_sources: 0,
            omitted: 0
        }
    ));
    assert_eq!(
        outcome
            .page(&store, &identity, 0, 2, &|| true, &|| true)
            .unwrap(),
        ["first", "second"]
    );

    let mut contexts = vec![context.clone(); 4];
    contexts[0].scope = rank::Scope::Project("another-project".into());
    contexts[1].scene = "another-scene".into();
    contexts[2].dimension = rank::Dimension::Materials;
    contexts[3].scope_version += 1;
    for changed in &contexts {
        let changed_id = Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: changed,
            space: &space,
            candidates: &cs,
        }
        .identity(&store);
        assert_ne!(changed_id, identity);
        assert!(outcome
            .page(&store, &changed_id, 0, 2, &|| true, &|| true)
            .err()
            .unwrap()
            .starts_with("PREFERENCE_STALE"));
    }
    let other_space = rank::Space {
        id: "another-space".into(),
        dimensions: 512,
    };
    let changed_query = Request {
        query_fingerprint: "another-query",
        algorithm: rank::Algorithm::Current,
        context: &context,
        space: &space,
        candidates: &cs,
    }
    .identity(&store);
    assert_ne!(changed_query, identity);
    assert!(outcome
        .page(&store, &changed_query, 0, 2, &|| true, &|| true)
        .err()
        .unwrap()
        .starts_with("PREFERENCE_STALE"));
    assert!(run(
        &store,
        Request {
            query_fingerprint: "",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &|| true
    )
    .err()
    .unwrap()
    .starts_with("INVALID_INPUT"));
    assert_ne!(
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &other_space,
            candidates: &cs
        }
        .identity(&store),
        identity
    );
    let reversed: Vec<_> = cs.iter().rev().cloned().collect();
    assert_ne!(
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &reversed
        }
        .identity(&store),
        identity
    );
    let other_store = Store::open(&store.root.parent().unwrap().join("another-library")).unwrap();
    assert_ne!(
        Request {
            query_fingerprint: "test-query",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs
        }
        .identity(&other_store),
        identity
    );
}

#[test]
fn detached_resolution_releases_main_lock_and_retains_reader_for_pages() {
    use std::sync::{Arc, Mutex};
    let (_temp, store, context, cs) = indexed_fixture();
    let stamp = crate::retrieval::data_stamp(&store).unwrap();
    let root = store.root.clone();
    let shared = Arc::new(Mutex::new(store));
    let checks = Cell::new(0);
    let current = || {
        assert!(
            shared.try_lock().is_ok(),
            "Preference checks must run outside the main lock"
        );
        checks.set(checks.get() + 1);
        true
    };
    let baseline = || {
        let store = shared.lock().unwrap();
        crate::retrieval::data_stamp(&store).unwrap() == stamp
    };
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &current);
    let result = run_detached(
        shared.clone(),
        Request {
            query_fingerprint: "detached",
            algorithm: rank::Algorithm::Current,
            context: &context,
            space: &space,
            candidates: &cs,
        },
        &budget,
        &baseline,
    )
    .unwrap();
    assert!(checks.get() > 10);
    assert_eq!(result.reader.conn.total_changes(), 0);
    assert!(result
        .reader
        .conn
        .execute("UPDATE library_meta SET value=value WHERE key='id'", [])
        .is_err());
    let first = result
        .page(&shared, &result.outcome.identity, 0, 7, &current, &baseline)
        .unwrap();
    assert_eq!(first, result.outcome.ids[..7]);
    let other = Store::open(&root).unwrap();
    other
        .conn
        .execute(
            "UPDATE preference_feedback SET version=version+1 WHERE decision IS NOT NULL",
            [],
        )
        .unwrap();
    assert!(result
        .page(&shared, &result.outcome.identity, 7, 7, &current, &|| true)
        .err()
        .unwrap()
        .starts_with("PREFERENCE_STALE"));
    let replacement = Store::open(&root.parent().unwrap().join("replacement")).unwrap();
    *shared.lock().unwrap() = replacement;
    assert!(result
        .page(&shared, &result.outcome.identity, 0, 7, &current, &|| true)
        .err()
        .unwrap()
        .starts_with("PREFERENCE_CANCELLED"));
}

#[test]
fn preference_reader_refuses_missing_wrong_identity_and_old_schema() {
    let (temp, store, _) = fixture(0);
    let id: String = store
        .conn
        .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(signals::open_reader(&store.root, "another-library").is_err());
    let missing = temp.path().join("missing-library");
    assert!(signals::open_reader(&missing, &id).is_err());
    assert!(!missing.exists());
    store.conn.pragma_update(None, "user_version", 18).unwrap();
    assert!(signals::open_reader(&store.root, &id).is_err());
    let version: i64 = store
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .unwrap();
    assert_eq!(version, 18);
}

#[test]
fn algorithm_identity_prevents_cross_algorithm_pages() {
    let (_temp, store, context) = fixture(0);
    let cs = candidates();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let legacy = Request {
        query_fingerprint: "algorithm-check",
        algorithm: rank::Algorithm::Current,
        context: &context,
        space: &space,
        candidates: &cs,
    };
    let guarded = Request {
        query_fingerprint: "algorithm-check",
        algorithm: rank::Algorithm::Top5Guard,
        context: &context,
        space: &space,
        candidates: &cs,
    };
    let old_identity = legacy.identity(&store);
    let new_identity = guarded.identity(&store);
    assert_ne!(old_identity, new_identity);
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
    let result = run(&store, guarded, &budget, &|| true).unwrap();
    assert!(result
        .page(&store, &new_identity, 0, 2, &|| true, &|| true)
        .is_ok());
    assert!(result
        .page(&store, &old_identity, 0, 2, &|| true, &|| true)
        .unwrap_err()
        .starts_with("PREFERENCE_STALE"));
}

#[test]
fn top5_algorithm_resolves_admitted_vectors_and_retains_guarded_pages() {
    let (_temp, store, context, cs) = indexed_fixture();
    let space = rank::Space {
        id: crate::visual_host::SPACE.into(),
        dimensions: 512,
    };
    let request = Request {
        query_fingerprint: "top5-admitted-query",
        algorithm: rank::Algorithm::Top5Guard,
        context: &context,
        space: &space,
        candidates: &cs,
    };
    let identity = request.identity(&store);
    let budget = Budget::new(Instant::now() + Duration::from_secs(60), &|| true);
    let outcome = run(&store, request, &budget, &|| true).unwrap();
    assert!(matches!(
        outcome.explanation,
        Explanation::Resolved {
            positive_sources: 3,
            ..
        }
    ));
    let baseline: Vec<_> = cs.iter().map(|c| c.id.clone()).collect();
    assert_eq!(
        outcome.ids[..5]
            .iter()
            .collect::<std::collections::BTreeSet<_>>(),
        baseline[..5].iter().collect()
    );
    let page = outcome
        .page(&store, &identity, 0, 5, &|| true, &|| true)
        .unwrap();
    assert_eq!(page, outcome.ids[..5]);
    assert_eq!(outcome.ids[0], baseline[0]);
    assert_eq!(outcome.ids[10], baseline[10]);
}

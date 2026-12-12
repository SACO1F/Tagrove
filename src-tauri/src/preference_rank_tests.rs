use super::*;
fn context() -> Context {
    Context {
        scope: Scope::Library,
        scene: "展馆".into(),
        dimension: Dimension::Overall,
        scope_version: 1,
    }
}
fn space() -> Space {
    Space {
        id: "approved-test-space".into(),
        dimensions: 2,
    }
}
fn vector(x: f64, y: f64) -> Vector {
    Vector {
        space: space().id,
        values: normalize(vec![x, y]).unwrap(),
    }
}
fn signals() -> Vec<Signal> {
    (0..3)
        .map(|i| Signal {
            context: context(),
            target_id: format!("t{i}"),
            source_id: format!("s{i}"),
            source_stamp: "revision-1".into(),
            version: 1,
            current: true,
            decision: Decision::Liked,
            vector: Some(vector(1., 0.)),
        })
        .collect()
}
fn candidates() -> Vec<Candidate> {
    (0..50)
        .map(|i| {
            let angle = if i == 0 {
                std::f64::consts::PI
            } else {
                std::f64::consts::PI * (i - 1) as f64 / 49.
            };
            Candidate {
                id: format!("c{i}"),
                pinned: false,
                vector: Some(vector(angle.cos(), angle.sin())),
            }
        })
        .collect()
}
fn run(cs: &[Candidate], ss: &[Signal]) -> Outcome {
    rank(true, Mode::Continue, &context(), &space(), cs, ss).unwrap()
}
#[test]
fn disabled_is_exact_baseline_without_touching_invalid_signals() {
    let cs = candidates();
    let mut ss = signals();
    ss[0].context.scene = "".into();
    ss[0].vector.as_mut().unwrap().values[0] = f64::NAN;
    let result = rank(false, Mode::Continue, &context(), &space(), &cs, &ss).unwrap();
    assert_eq!(
        result.ids,
        cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>()
    );
    assert_eq!(result.reason, Some(Reason::Disabled));
    assert_eq!(result.positive_sources, 0);
}
#[test]
fn sources_are_deduplicated_and_stale_or_missing_vectors_do_not_count() {
    let cs = candidates();
    let mut ss = signals();
    for s in &mut ss {
        s.source_id = "same-file".into();
    }
    assert_eq!(run(&cs, &ss).reason, Some(Reason::InsufficientSources));
    let mut ss = signals();
    ss[0].current = false;
    ss[1].vector = None;
    let r = run(&cs, &ss);
    assert_eq!(r.skipped, 2);
    assert_eq!(r.positive_sources, 1);
    assert_eq!(r.reason, Some(Reason::InsufficientSources));
    let mut ss = signals();
    ss.iter_mut()
        .for_each(|s| s.decision = Decision::Unsuitable);
    assert_eq!(run(&cs, &ss).reason, Some(Reason::InsufficientSources));
}
#[test]
fn invalid_spaces_vectors_contexts_and_revisions_are_rejected() {
    let cs = candidates();
    for v in [
        vec![f64::NAN, 0.],
        vec![f64::INFINITY, 0.],
        vec![0., 0.],
        vec![1.],
        vec![2., 0.],
    ] {
        let mut ss = signals();
        ss[0].vector.as_mut().unwrap().values = v;
        assert_eq!(run(&cs, &ss).reason, Some(Reason::InvalidVector));
    }
    let mut ss = signals();
    ss[0].vector.as_mut().unwrap().space = "other-space".into();
    assert_eq!(run(&cs, &ss).reason, Some(Reason::IncompatibleSpace));
    let mut ss = signals();
    ss[0].context.scope = Scope::Project("other".into());
    assert!(rank(true, Mode::Continue, &context(), &space(), &cs, &ss).is_err());
    let mut ss = signals();
    ss[0].context.dimension = Dimension::Materials;
    assert!(rank(true, Mode::Continue, &context(), &space(), &cs, &ss).is_err());
    let mut ss = signals();
    ss[1].source_id = ss[0].source_id.clone();
    ss[1].source_stamp = "revision-2".into();
    assert!(rank(true, Mode::Continue, &context(), &space(), &cs, &ss).is_err());
    let mut ss = signals();
    ss[1].target_id = ss[0].target_id.clone();
    assert!(rank(true, Mode::Continue, &context(), &space(), &cs, &ss).is_err());
}
#[test]
fn centroid_cancellation_is_an_explicit_fallback() {
    let mut ss = signals();
    ss[0].vector = Some(vector(1., 0.));
    ss[1].vector = Some(vector(-0.5, 3f64.sqrt() / 2.));
    ss[2].vector = Some(vector(-0.5, -3f64.sqrt() / 2.));
    assert_eq!(
        run(&candidates(), &ss).reason,
        Some(Reason::DegenerateCentroid)
    );
    let mut ss = signals();
    for (i, x) in [1., -1.].into_iter().enumerate() {
        let mut s = ss[0].clone();
        s.target_id = format!("negative-{i}");
        s.source_id = format!("negative-source-{i}");
        s.decision = Decision::Unsuitable;
        s.vector = Some(vector(x, 0.));
        ss.push(s);
    }
    assert_eq!(
        run(&candidates(), &ss).reason,
        Some(Reason::DegenerateCentroid)
    );
}
#[test]
fn actual_reordering_preserves_candidates_and_respects_three_position_limit() {
    let cs = candidates();
    let result = run(&cs, &signals());
    assert!(result.reason.is_none());
    assert_ne!(result.ids[0], cs[0].id);
    assert_eq!(
        result.ids.iter().collect::<BTreeSet<_>>(),
        cs.iter().map(|c| &c.id).collect::<BTreeSet<_>>()
    );
    for (j, id) in result.ids.iter().enumerate() {
        let i = cs.iter().position(|c| &c.id == id).unwrap();
        assert!(i.abs_diff(j) <= 3);
    }
    let mut reversed = signals();
    reversed.reverse();
    assert_eq!(result.ids, run(&cs, &reversed).ids);
}
#[test]
fn pinned_and_missing_vector_slots_cannot_be_crossed() {
    let mut cs = candidates();
    cs[10].pinned = true;
    cs[25].vector = None;
    cs[40].pinned = true;
    let result = run(&cs, &signals());
    for i in [10, 25, 40] {
        assert_eq!(result.ids[i], cs[i].id);
    }
    for (j, id) in result.ids.iter().enumerate() {
        let i = cs.iter().position(|c| &c.id == id).unwrap();
        for wall in [10, 25, 40] {
            assert_eq!(i < wall, j < wall);
        }
        assert!(i.abs_diff(j) <= 3);
    }
    let mut cs = candidates();
    cs[0].vector.as_mut().unwrap().space = "wrong".into();
    assert_eq!(run(&cs, &signals()).reason, Some(Reason::IncompatibleSpace));
}
#[test]
fn unsupported_modes_and_invalid_budgets_do_not_publish_new_order() {
    for mode in [Mode::Diverge, Mode::Cross] {
        let r = rank(true, mode, &context(), &space(), &candidates(), &signals()).unwrap();
        assert_eq!(r.reason, Some(Reason::ModeNotReady));
    }
    let mut cs = candidates();
    cs.push(cs[0].clone());
    assert!(rank(true, Mode::Continue, &context(), &space(), &cs, &signals()).is_err());
    let mut cs = candidates();
    cs[1].id = cs[0].id.clone();
    assert!(rank(false, Mode::Continue, &context(), &space(), &cs, &[]).is_err());
    let empty = run(&[], &signals());
    assert!(empty.ids.is_empty());
    assert_eq!(empty.reason, Some(Reason::Unchanged));
}
#[test]
fn bounded_selection_exhaustive_small_permutations_and_large_adversarial_orders() {
    fn permutations(xs: &mut [usize], at: usize) {
        if at == xs.len() {
            let utility: Vec<_> = xs.iter().map(|x| *x as f64).collect();
            let order = bounded_order(&utility);
            assert_eq!(
                order.iter().copied().collect::<BTreeSet<_>>().len(),
                xs.len()
            );
            for (j, i) in order.iter().enumerate() {
                assert!(i.abs_diff(j) <= 3);
            }
            return;
        }
        for i in at..xs.len() {
            xs.swap(at, i);
            permutations(xs, at + 1);
            xs.swap(at, i);
        }
    }
    for n in 0..=8 {
        permutations(&mut (0..n).collect::<Vec<_>>(), 0);
    }
    let mut seed = 7u64;
    for _ in 0..2000 {
        let utility: Vec<_> = (0..50)
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                (seed >> 32) as f64
            })
            .collect();
        let order = bounded_order(&utility);
        assert_eq!(order.iter().copied().collect::<BTreeSet<_>>().len(), 50);
        for (j, i) in order.iter().enumerate() {
            assert!(i.abs_diff(j) <= 3);
        }
    }
}
#[test]
fn region_multiplicity_cannot_increase_a_sources_mass() {
    let mut groups = BTreeMap::new();
    groups.insert("file-a".into(), vec![vec![1., 0.]]);
    groups.insert("file-b".into(), vec![vec![0., 1.]]);
    let first = centroid(&groups, 2).unwrap();
    groups.insert("file-a".into(), vec![vec![1., 0.]; 40]);
    assert_eq!(centroid(&groups, 2).unwrap(), first);
}

#[test]
fn weak_preference_does_not_force_a_change_when_baseline_dominates() {
    let mut cs = candidates();
    for (i, c) in cs.iter_mut().enumerate() {
        let angle = std::f64::consts::PI * (49 - i) as f64 / 49.;
        c.vector = Some(vector(angle.cos(), angle.sin()));
    }
    let r = run(&cs, &signals());
    assert_eq!(r.reason, Some(Reason::Unchanged));
    assert_eq!(r.ids, cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
}

#[test]
fn top5_guard_preserves_membership_pins_and_three_position_limit() {
    for pinned in [None, Some(2), Some(4), Some(5), Some(10)] {
        let mut cs = candidates();
        if let Some(i) = pinned {
            cs[i].pinned = true;
        }
        cs[8].vector = None;
        let result = rank_with_algorithm(
            Algorithm::Top5Guard,
            true,
            Mode::Continue,
            &context(),
            &space(),
            &cs,
            &signals(),
        )
        .unwrap();
        let baseline: Vec<_> = cs.iter().map(|c| c.id.clone()).collect();
        assert_eq!(
            result.ids[..5].iter().collect::<BTreeSet<_>>(),
            baseline[..5].iter().collect()
        );
        assert_eq!(
            result.ids.iter().collect::<BTreeSet<_>>(),
            baseline.iter().collect()
        );
        for (i, id) in result.ids.iter().enumerate() {
            let old = baseline.iter().position(|v| v == id).unwrap();
            assert!(i.abs_diff(old) <= 3);
        }
        for i in (0..cs.len()).filter(|i| cs[*i].pinned || cs[*i].vector.is_none()) {
            assert_eq!(result.ids[i], baseline[i]);
            assert_eq!(
                result.ids[..i].iter().collect::<BTreeSet<_>>(),
                baseline[..i].iter().collect()
            );
        }
    }
}
#[test]
fn algorithms_keep_disabled_legacy_and_insufficient_source_contracts() {
    let cs = candidates();
    let ss = signals();
    assert_ne!(Algorithm::Current.id(), Algorithm::Top5Guard.id());
    assert_eq!(
        rank_with_algorithm(
            Algorithm::Current,
            true,
            Mode::Continue,
            &context(),
            &space(),
            &cs,
            &ss
        )
        .unwrap()
        .ids,
        rank(true, Mode::Continue, &context(), &space(), &cs, &ss)
            .unwrap()
            .ids
    );
    let mut invalid = ss.clone();
    invalid[0].vector.as_mut().unwrap().values[0] = f64::NAN;
    let disabled = rank_with_algorithm(
        Algorithm::Top5Guard,
        false,
        Mode::Continue,
        &context(),
        &space(),
        &cs,
        &invalid,
    )
    .unwrap();
    assert_eq!(
        disabled.ids,
        cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>()
    );
    assert_eq!(disabled.reason, Some(Reason::Disabled));
    assert_eq!(
        rank_with_algorithm(
            Algorithm::Top5Guard,
            true,
            Mode::Continue,
            &context(),
            &space(),
            &cs,
            &ss[..2]
        )
        .unwrap()
        .reason,
        Some(Reason::InsufficientSources)
    );
}

#[test]
fn top5_guard_matches_python_on_both_real_task_similarity_rankings() {
    let fixtures: serde_json::Value = serde_json::from_str(include_str!(
        "../../scripts/search-eval/preferences-top5-parity.json"
    ))
    .unwrap();
    for case in fixtures.as_array().unwrap() {
        let cs: Vec<_> = case["scores"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, score)| {
                let x = score.as_f64().unwrap();
                Candidate {
                    id: format!("c{i}"),
                    pinned: false,
                    vector: Some(vector(x, (1. - x * x).sqrt())),
                }
            })
            .collect();
        let expected: Vec<_> = case["expectedIndices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| format!("c{}", i.as_u64().unwrap()))
            .collect();
        let result = rank_with_algorithm(
            Algorithm::Top5Guard,
            true,
            Mode::Continue,
            &context(),
            &space(),
            &cs,
            &signals(),
        )
        .unwrap();
        assert_eq!(result.ids, expected, "{}", case["task"]);
    }
}

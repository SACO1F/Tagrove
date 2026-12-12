//! Development-only strategies. Not compiled into the application.
use super::*;
fn explore(
    lambda: f64,
    groups: Option<&BTreeMap<String, String>>,
    cross: bool,
    context: &Context,
    space: &Space,
    candidates: &[Candidate],
    signals: &[Signal],
) -> Result<Outcome, &'static str> {
    if !lambda.is_finite() || !(0.0..=0.05).contains(&lambda) {
        return Err("invalid exploration coefficient");
    }
    let mut result = experiment(0.1, context, space, candidates, signals)?;
    if result
        .reason
        .as_ref()
        .is_some_and(|r| *r != Reason::Unchanged)
    {
        return Ok(result);
    }
    if cross
        && (groups.is_none()
            || candidates
                .iter()
                .filter(|c| !c.pinned && c.vector.is_some())
                .any(|c| {
                    !groups
                        .unwrap()
                        .get(&c.id)
                        .is_some_and(|g| !g.trim().is_empty() && g.len() <= 128)
                })
            || candidates
                .iter()
                .filter(|c| !c.pinned && c.vector.is_some())
                .filter_map(|c| groups.unwrap().get(&c.id))
                .collect::<BTreeSet<_>>()
                .len()
                < 2)
    {
        result.reason = Some(Reason::ModeNotReady);
        return Ok(result);
    }
    let continuation = result.ids.clone();
    let mut start = 0;
    while start < candidates.len() {
        if candidates[start].pinned || candidates[start].vector.is_none() {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end < candidates.len() && !candidates[end].pinned && candidates[end].vector.is_some()
        {
            end += 1;
        }
        let mut remaining: BTreeSet<_> = (start..end).collect();
        let mut selected: Vec<usize> = vec![];
        for j in start..end {
            let first = *remaining.first().unwrap();
            let score = |i: usize| {
                let prior = continuation
                    .iter()
                    .position(|id| id == &candidates[i].id)
                    .unwrap() as f64
                    / (candidates.len().saturating_sub(1).max(1) as f64);
                let penalty = if cross {
                    let g = &groups.unwrap()[&candidates[i].id];
                    selected
                        .iter()
                        .filter(|k| &groups.unwrap()[&candidates[**k].id] == g)
                        .count() as f64
                        / (selected.len().max(1) as f64)
                } else {
                    selected
                        .iter()
                        .map(|k| {
                            dot(
                                &candidates[i].vector.as_ref().unwrap().values,
                                &candidates[*k].vector.as_ref().unwrap().values,
                            )
                            .max(0.)
                        })
                        .fold(0., f64::max)
                };
                prior + lambda * penalty
            };
            let choice = if first + SHIFT <= j {
                first
            } else {
                *remaining
                    .iter()
                    .filter(|i| **i <= j + SHIFT)
                    .min_by(|a, b| score(**a).total_cmp(&score(**b)).then(a.cmp(b)))
                    .unwrap()
            };
            remaining.remove(&choice);
            selected.push(choice);
            result.ids[j] = candidates[choice].id.clone();
        }
        start = end;
    }
    result.reason = if result.ids.iter().zip(candidates).all(|(id, c)| id == &c.id) {
        Some(Reason::Unchanged)
    } else {
        None
    };
    Ok(result)
}
#[test]
fn constraints_and_missing_groups() {
    let fixture: serde_json::Value = serde_json::from_slice(
        &std::fs::read(
            super::experiment_tests::workspace()
                .join("scripts/search-eval/preferences-development-v1.json"),
        )
        .unwrap(),
    )
    .unwrap();
    for case in fixture["cases"].as_array().unwrap() {
        let (cs, ss, c, sp) = super::experiment_tests::inputs(case);
        let groups: BTreeMap<String, String> = case["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["id"].as_str().unwrap().into(),
                    format!("explicit-fixture-{}", i["group"]),
                )
            })
            .collect();
        assert_eq!(
            explore(0.02, None, true, &c, &sp, &cs, &ss).unwrap().reason,
            Some(Reason::ModeNotReady)
        );
        for mode in [Mode::Diverge, Mode::Cross] {
            assert_eq!(
                rank(true, mode, &c, &sp, &cs, &ss).unwrap().reason,
                Some(Reason::ModeNotReady)
            );
        }
        let movable = cs.iter().find(|c| !c.pinned && c.vector.is_some()).unwrap();
        for invalid in [
            None,
            Some(String::new()),
            Some(" ".into()),
            Some("x".repeat(129)),
        ] {
            let mut incomplete = groups.clone();
            if let Some(value) = invalid {
                incomplete.insert(movable.id.clone(), value);
            } else {
                incomplete.remove(&movable.id);
            }
            assert_eq!(
                explore(0.02, Some(&incomplete), true, &c, &sp, &cs, &ss)
                    .unwrap()
                    .reason,
                Some(Reason::ModeNotReady)
            );
        }
        let single_group = cs.iter().map(|c| (c.id.clone(), "one".into())).collect();
        assert_eq!(
            explore(0.02, Some(&single_group), true, &c, &sp, &cs, &ss)
                .unwrap()
                .reason,
            Some(Reason::ModeNotReady)
        );
        for coefficient in [-0.01, 0.051, f64::INFINITY] {
            assert!(explore(coefficient, Some(&groups), false, &c, &sp, &cs, &ss).is_err());
        }
        assert_eq!(
            explore(0.02, Some(&groups), false, &c, &sp, &cs, &ss[..2])
                .unwrap()
                .reason,
            Some(Reason::InsufficientSources)
        );
        for cross in [false, true] {
            for coefficient in [0., 0.01, 0.02, 0.05] {
                let r = explore(coefficient, Some(&groups), cross, &c, &sp, &cs, &ss).unwrap();
                invariants(&cs, &r.ids);
                if coefficient == 0. {
                    assert_eq!(r.ids, experiment(0.1, &c, &sp, &cs, &ss).unwrap().ids);
                }
            }
        }
    }
    assert!(explore(
        f64::NAN,
        None,
        false,
        &Context {
            scope: Scope::Library,
            scene: "x".into(),
            dimension: Dimension::Overall,
            scope_version: 1
        },
        &Space {
            id: "x".into(),
            dimensions: 1
        },
        &[],
        &[]
    )
    .is_err());
}
fn invariants(cs: &[Candidate], ids: &[String]) {
    assert_eq!(
        ids.iter().collect::<BTreeSet<_>>(),
        cs.iter().map(|c| &c.id).collect::<BTreeSet<_>>()
    );
    for (j, id) in ids.iter().enumerate() {
        let i = cs.iter().position(|c| &c.id == id).unwrap();
        assert!(i.abs_diff(j) <= 3);
        for wall in 0..cs.len() {
            if cs[wall].pinned || cs[wall].vector.is_none() {
                if wall == j {
                    assert_eq!(i, j);
                }
                assert_eq!(i < wall, j < wall);
            }
        }
    }
}
#[test]
#[ignore = "Explicit F02 exploration synthetic development comparison only"]
fn exploration_comparison() {
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
    let root = super::experiment_tests::workspace();
    let bytes =
        std::fs::read(root.join("scripts/search-eval/preferences-development-v1.json")).unwrap();
    let fixture: Value = serde_json::from_slice(&bytes).unwrap();
    let output = root.join("qa/preferences-f02-s03-exploration-v2");
    assert!(!output.exists());
    std::fs::create_dir_all(&output).unwrap();
    let mut records = vec![];
    for case in fixture["cases"].as_array().unwrap() {
        let (cs, ss, c, sp) = super::experiment_tests::inputs(case);
        let baseline = cs.iter().map(|c| c.id.clone()).collect::<Vec<_>>();
        let continuation = experiment(0.1, &c, &sp, &cs, &ss).unwrap();
        let groups = case["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["id"].as_str().unwrap().into(),
                    format!("explicit-fixture-{}", i["group"]),
                )
            })
            .collect();
        for cross in [false, true] {
            for lambda in [0.01, 0.02, 0.05] {
                let result = explore(lambda, Some(&groups), cross, &c, &sp, &cs, &ss).unwrap();
                invariants(&cs, &result.ids);
                let mut cs512 = cs.clone();
                for candidate in &mut cs512 {
                    if let Some(v) = &mut candidate.vector {
                        v.values.resize(512, 0.);
                        v.space = "synthetic-padded-512-dev-v1".into();
                    }
                }
                let mut ss512 = ss.clone();
                for signal in &mut ss512 {
                    signal.vector.as_mut().unwrap().values.resize(512, 0.);
                    signal.vector.as_mut().unwrap().space = "synthetic-padded-512-dev-v1".into();
                }
                let sp512 = Space {
                    id: "synthetic-padded-512-dev-v1".into(),
                    dimensions: 512,
                };
                let r512 =
                    explore(lambda, Some(&groups), cross, &c, &sp512, &cs512, &ss512).unwrap();
                assert_eq!(r512.ids, result.ids);
                let mut times = vec![];
                for _ in 0..20 {
                    let at = std::time::Instant::now();
                    std::hint::black_box(
                        explore(lambda, Some(&groups), cross, &c, &sp512, &cs512, &ss512).unwrap(),
                    );
                    times.push(at.elapsed().as_nanos() as u64);
                }
                times.sort();
                records.push(json!({"case":case["id"],"mode":if cross{"cross-fixture"}else{"diverge"},"lambda":lambda,"baseline":baseline,"continuation":continuation.ids,"ranked":result.ids,"before":super::experiment_tests::metrics(&baseline,case),"continuationMetrics":super::experiment_tests::metrics(&continuation.ids,case),"after":super::experiment_tests::metrics(&result.ids,case),"padded512CoreMedianNs":times[10]}));
            }
        }
    }
    std::fs::write(output.join("report.json"),serde_json::to_vec_pretty(&json!({"kind":"synthetic-development-only","fixtureSha256":format!("{:x}",Sha256::digest(bytes)),"independentTestExecuted":false,"dimensionsNote":"512 dimensions are zero-padded synthetic vectors, not real embeddings","groupProvenance":"explicit synthetic fixture mapping, not user domains","invariantViolations":0,"records":records})).unwrap()).unwrap();
}

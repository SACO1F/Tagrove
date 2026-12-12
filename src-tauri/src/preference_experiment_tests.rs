use super::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
pub(super) fn workspace() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| p.join("package.json").is_file() && p.join("src-tauri/Cargo.toml").is_file())
        .unwrap()
        .to_path_buf()
}
pub(super) fn inputs(v: &Value) -> (Vec<Candidate>, Vec<Signal>, Context, Space) {
    let context = Context {
        scope: Scope::Library,
        scene: "synthetic exhibition".into(),
        dimension: Dimension::Overall,
        scope_version: 1,
    };
    let space = Space {
        id: "synthetic-4d-dev-v1".into(),
        dimensions: 4,
    };
    let candidates = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| Candidate {
            id: i["id"].as_str().unwrap().into(),
            pinned: i["pinned"].as_bool().unwrap(),
            vector: if i["missing"].as_bool().unwrap() {
                None
            } else {
                Some(Vector {
                    space: space.id.clone(),
                    values: serde_json::from_value(i["vector"].clone()).unwrap(),
                })
            },
        })
        .collect();
    let signals = (0..3)
        .map(|i| Signal {
            context: context.clone(),
            target_id: format!("simulated-{i}"),
            source_id: format!("simulated-source-{i}"),
            source_stamp: "fixture-v1".into(),
            version: 1,
            current: true,
            decision: Decision::Liked,
            vector: Some(Vector {
                space: space.id.clone(),
                values: vec![0., 1., 0., 0.],
            }),
        })
        .collect();
    (candidates, signals, context, space)
}
pub(super) fn metrics(ids: &[String], fixture: &Value) -> Value {
    let items = fixture["items"].as_array().unwrap();
    let top: Vec<_> = ids
        .iter()
        .take(10)
        .map(|id| items.iter().find(|i| i["id"] == *id).unwrap())
        .collect();
    let dcg = |grades: &[u64]| {
        grades
            .iter()
            .enumerate()
            .map(|(i, g)| (2f64.powi(*g as i32) - 1.) / ((i + 2) as f64).log2())
            .sum::<f64>()
    };
    let mut ideal: Vec<_> = items.iter().map(|i| i["grade"].as_u64().unwrap()).collect();
    ideal.sort_by(|a, b| b.cmp(a));
    let grades: Vec<_> = top.iter().map(|i| i["grade"].as_u64().unwrap()).collect();
    let mut distances = vec![];
    let mut duplicate = 0;
    for i in 0..top.len() {
        for j in i + 1..top.len() {
            if top[i]["missing"] == true || top[j]["missing"] == true {
                continue;
            }
            let a: Vec<f64> = serde_json::from_value(top[i]["vector"].clone()).unwrap();
            let b: Vec<f64> = serde_json::from_value(top[j]["vector"].clone()).unwrap();
            let cosine = dot(&a, &b);
            distances.push(1. - cosine);
            if cosine > 0.95 {
                duplicate += 1;
            }
        }
    }
    json!({"ndcg10":dcg(&grades)/dcg(&ideal[..10]),"precision10":grades.iter().filter(|g|**g>=2).count() as f64/10.,"simulatedTaste10":top.iter().filter(|i|i["taste"]==true).count() as f64/10.,"pairDistance":if distances.is_empty(){0.}else{distances.iter().sum::<f64>()/distances.len() as f64},"measuredPairs":distances.len(),"nearDuplicateFraction":if distances.is_empty(){0.}else{duplicate as f64/distances.len() as f64},"syntheticGroupCoverage":top.iter().map(|i|i["group"].as_u64().unwrap()).collect::<BTreeSet<_>>().len()})
}
#[test]
fn experiment_weight_boundary_and_default_parity() {
    let fixture: Value = serde_json::from_slice(
        &std::fs::read(workspace().join("scripts/search-eval/preferences-development-v1.json"))
            .unwrap(),
    )
    .unwrap();
    let (cs, ss, c, sp) = inputs(&fixture["cases"][0]);
    assert_eq!(
        rank(true, Mode::Continue, &c, &sp, &cs, &ss).unwrap().ids,
        experiment(0.1, &c, &sp, &cs, &ss).unwrap().ids
    );
    for w in [f64::NAN, -0.1, 0.26] {
        assert!(experiment(w, &c, &sp, &cs, &ss).is_err());
    }
}
#[test]
#[ignore = "Explicit synthetic F02 development evaluation; never uses real libraries or independent test seeds"]
fn development_comparison() {
    let root = workspace();
    let bytes =
        std::fs::read(root.join("scripts/search-eval/preferences-development-v1.json")).unwrap();
    let fixture: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(fixture["kind"], "synthetic-development-only");
    let output = root.join("qa/preferences-f02-s03-development-v1");
    assert!(
        !output.exists(),
        "Choose a new version instead of overwriting evidence"
    );
    std::fs::create_dir_all(&output).unwrap();
    let mut records = vec![];
    for case in fixture["cases"].as_array().unwrap() {
        let (cs, ss, c, sp) = inputs(case);
        let baseline: Vec<_> = cs.iter().map(|c| c.id.clone()).collect();
        let off = rank(false, Mode::Continue, &c, &sp, &cs, &ss).unwrap();
        assert_eq!(off.ids, baseline);
        for weight in [0., 0.05, 0.1, 0.2] {
            let result = experiment(weight, &c, &sp, &cs, &ss).unwrap();
            assert_eq!(
                result.ids.iter().collect::<BTreeSet<_>>(),
                baseline.iter().collect::<BTreeSet<_>>()
            );
            let mut max_shift = 0;
            let mut changed = 0;
            for (j, id) in result.ids.iter().enumerate() {
                let original = baseline.iter().position(|x| x == id).unwrap();
                max_shift = max_shift.max(original.abs_diff(j));
                assert!(original.abs_diff(j) <= 3);
                if cs[j].pinned || cs[j].vector.is_none() {
                    assert_eq!(original, j);
                }
                for wall in 0..cs.len() {
                    if cs[wall].pinned || cs[wall].vector.is_none() {
                        assert_eq!(original < wall, j < wall);
                    }
                }
                if j != original {
                    changed += 1;
                }
            }
            let mut timings = vec![];
            for _ in 0..100 {
                let at = std::time::Instant::now();
                std::hint::black_box(experiment(weight, &c, &sp, &cs, &ss).unwrap());
                timings.push(at.elapsed().as_nanos() as u64);
            }
            timings.sort();
            records.push(json!({"case":case["id"],"weight":weight,"baseline":baseline,"ranked":result.ids,"before":metrics(&baseline,case),"after":metrics(&result.ids,case),"changedPositions":changed,"maxShift":max_shift,"medianCoreNanoseconds":timings[50],"unavailableModes":{"diverge":format!("{:?}",rank(true,Mode::Diverge,&c,&sp,&cs,&ss).unwrap().reason),"cross":format!("{:?}",rank(true,Mode::Cross,&c,&sp,&cs,&ss).unwrap().reason)}}));
        }
    }
    let report = json!({"kind":"synthetic-development-only","algorithm":ALGORITHM,"fixtureSha256":format!("{:x}",Sha256::digest(&bytes)),"independentTestExecuted":false,"modelCalls":0,"invariantViolations":0,"timingScope":"warm pure core; excludes DB, source validation, vector IO and UI","records":records});
    std::fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

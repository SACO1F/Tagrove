use super::*;
use crate::{fsops, search};
use std::fs;
struct F {
    d: fsops::TmpDir,
    s: Store,
}
impl F {
    fn new() -> Self {
        let d = fsops::TmpDir::new();
        let s = Store::open(&d.path().join("library")).unwrap();
        s.search_control("enable").unwrap();
        s.semantic_save(&json!({"config":{"enabled":true,"endpoint":"http://127.0.0.1:9999/v1","model":"fixture","maxRequests":100,"minSimilarity":0.35},"consent":true})).unwrap();
        Self { d, s }
    }
    fn add(&mut self, name: &str, text: &str) -> String {
        let p = self.d.path().join(name);
        fs::write(&p, text).unwrap();
        self.s.add_file(&fsops::inspect(&p).unwrap()).unwrap();
        while let Some(w) = self.s.search_next().unwrap() {
            self.s.search_commit(&w, search::read(&w)).unwrap();
        }
        self.s
            .conn
            .query_row("SELECT id FROM files WHERE name=?", [name], |r| r.get(0))
            .unwrap()
    }
    fn cache(&mut self, ids: &[String]) {
        let (_, works, c) = self.s.semantic_plan_for(Some(ids)).unwrap();
        let generation = self.s.semantic_begin().unwrap();
        for w in works {
            self.s
                .semantic_commit(&w, &c, generation, &vec![vec![1., 0.]; w.samples.len()])
                .unwrap();
        }
    }
    fn hits(&self, q: &Query) -> Vec<Hit> {
        self.s
            .semantic_rank_scoped(&self.s.semantic_config().unwrap(), &[1., 0.], q)
            .unwrap()
    }
}
fn q() -> Query {
    Query {
        text: "目标".into(),
        search_mode: "unified".into(),
        sort: "relevance".into(),
        limit: 1,
        ..Query::default()
    }
}

#[test]
fn parameterized_range_is_shared_before_semantic_distance() {
    let mut f = F::new();
    let a = f.add("a.txt", "同一主题");
    let b = f.add("b.txt", "同一主题的另一个输入");
    f.cache(&[a.clone(), b.clone()]);
    f.s.conn
        .execute(
            "UPDATE files SET favorite=1,added=10,modified=20 WHERE id=?",
            [&a],
        )
        .unwrap();
    // A corrupt out-of-scope vector must never even be decoded.
    f.s.conn
        .execute(
            "UPDATE semantic.embeddings SET vector=x'00' WHERE chunk_hash IN (SELECT chunk_hash FROM semantic.samples WHERE file_id=?)",
            [&b],
        )
        .unwrap();
    let query = Query {
        scope: "starred".into(),
        date_basis: "added".into(),
        from: Some(10),
        to: Some(11),
        ..q()
    };
    assert_eq!(
        f.hits(&query).iter().map(|h| &h.id).collect::<Vec<_>>(),
        vec![&a]
    );
    let range = FilterSpec::compile(&query).unwrap();
    let mut st =
        f.s.conn
            .prepare(&format!("SELECT f.id FROM files f{}", range.sql))
            .unwrap();
    let ids: Vec<String> = st
        .query_map(params_from_iter(range.args.iter()), |r| r.get(0))
        .unwrap()
        .collect::<std::result::Result<_, _>>()
        .unwrap();
    assert_eq!(ids, vec![a]);
    assert!(f
        .hits(&Query {
            from: Some(11),
            ..query
        })
        .is_empty());
}

#[test]
fn all_structural_filters_match_local_and_vector_candidates() {
    let mut f = F::new();
    let a = f.add("目标甲.txt", "目标正文");
    let b = f.add("目标乙.txt", "目标正文");
    f.cache(&[a.clone(), b.clone()]);
    let tag: String = f.s.create_tag("范围").unwrap().id;
    f.s.conn
        .execute(
            "INSERT INTO file_tags(file_id,tag_id,source) VALUES(?,?,'manual')",
            rusqlite::params![a, tag],
        )
        .unwrap();
    f.s.conn
        .execute(
            "UPDATE files SET favorite=1,added=1,modified=10 WHERE id=?",
            [&a],
        )
        .unwrap();
    f.s.conn
        .execute("UPDATE files SET added=20,modified=30 WHERE id=?", [&b])
        .unwrap();
    let cases = vec![
        Query {
            scope: "starred".into(),
            ..q()
        },
        Query {
            include: vec![tag.clone()],
            ..q()
        },
        Query {
            exclude: vec![tag],
            ..q()
        },
        Query {
            kinds: vec!["image".into()],
            ..q()
        },
        Query {
            status: "missing".into(),
            ..q()
        },
        Query {
            from: Some(10),
            to: Some(11),
            ..q()
        },
        Query {
            date_basis: "added".into(),
            from: Some(20),
            ..q()
        },
        Query {
            directory: f.d.path().to_string_lossy().into(),
            recursive: true,
            ..q()
        },
        Query {
            source_host: "example.com".into(),
            ..q()
        },
        Query {
            capture_kind: "web_page".into(),
            ..q()
        },
    ];
    for query in cases {
        let mut local: Vec<String> = local_candidates(&f.s, &query)
            .unwrap()
            .iter()
            .map(|v| v["id"].as_str().unwrap().into())
            .collect();
        let mut semantic: Vec<String> = f.hits(&query).into_iter().map(|h| h.id).collect();
        local.sort();
        semantic.sort();
        assert_eq!(local, semantic, "{query:?}");
    }
}

#[test]
fn session_pages_are_fixed_and_pagination_never_needs_embedding() {
    let mut f = F::new();
    let a = f.add("目标.txt", "目标正文");
    let b = f.add("related.txt", "相近含义");
    f.cache(&[a.clone(), b.clone()]);
    let control = Control::default();
    let query = q();
    let token = control
        .remember(
            &f.s,
            &query,
            &f.s.semantic_config().unwrap(),
            f.hits(&query),
            "legacy",
        )
        .unwrap();
    let first = control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token.clone(),
                ..query.clone()
            },
        )
        .unwrap();
    let second = control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token.clone(),
                offset: 1,
                ..query.clone()
            },
        )
        .unwrap();
    assert_eq!(first["files"][0]["id"], a);
    assert_eq!(second["files"][0]["id"], b);
    assert_eq!(first["total"], 2);
    assert_eq!(first["execution"]["modelRequests"], 0);
    assert_eq!(
        control
            .resolve(
                &f.s,
                &Query {
                    semantic_session: token,
                    limit: 100,
                    ..query
                }
            )
            .unwrap()["files"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn conditions_sort_and_scope_cannot_reuse_a_session() {
    let mut f = F::new();
    let a = f.add("目标.txt", "目标");
    f.cache(&[a]);
    let query = q();
    let control = Control::default();
    let token = control
        .remember(
            &f.s,
            &query,
            &f.s.semantic_config().unwrap(),
            f.hits(&query),
            "legacy",
        )
        .unwrap();
    for changed in [
        Query {
            kinds: vec!["image".into()],
            ..query.clone()
        },
        Query {
            directory: "D:\\elsewhere".into(),
            ..query.clone()
        },
        Query {
            search_scope: "name".into(),
            ..query.clone()
        },
        Query {
            sort: "name".into(),
            ..query.clone()
        },
        Query {
            from: Some(1),
            ..query.clone()
        },
        Query {
            text: "不同".into(),
            ..query.clone()
        },
    ] {
        assert!(control
            .resolve(
                &f.s,
                &Query {
                    semantic_session: token.clone(),
                    ..changed
                }
            )
            .unwrap_err()
            .starts_with("SEMANTIC_EXPIRED:"));
    }
}

#[test]
fn data_and_index_mutations_expire_sessions_including_external_writers() {
    let mut f = F::new();
    let a = f.add("目标.txt", "目标");
    f.cache(&[a.clone()]);
    let query = q();
    let control = Control::default();
    for sql in [
        "UPDATE files SET favorite=1-favorite",
        "UPDATE search.docs SET updated_at=updated_at+1",
        "UPDATE semantic.control SET generation=generation+1",
    ] {
        let token = control
            .remember(
                &f.s,
                &query,
                &f.s.semantic_config().unwrap(),
                f.hits(&query),
                "legacy",
            )
            .unwrap();
        f.s.conn.execute(sql, []).unwrap();
        assert!(control
            .resolve(
                &f.s,
                &Query {
                    semantic_session: token,
                    ..query.clone()
                }
            )
            .is_err());
    }
    let token = control
        .remember(
            &f.s,
            &query,
            &f.s.semantic_config().unwrap(),
            f.hits(&query),
            "legacy",
        )
        .unwrap();
    let path: String =
        f.s.conn
            .query_row(
                "SELECT file FROM pragma_database_list WHERE name='main'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    let other = rusqlite::Connection::open(path).unwrap();
    other.execute("UPDATE files SET favorite=0", []).unwrap();
    assert!(control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token,
                ..query
            }
        )
        .is_err());
}

#[test]
fn preview_is_reparsed_and_fingerprint_is_checked() {
    let mut f = F::new();
    f.add("目标.txt", "目标");
    let preview = json!({"text":"今天加入的文本","parser":"dates","timezone":"Asia/Shanghai"});
    let p = f.s.parsed_query_preview(&preview).unwrap();
    let request =
        Request::parse(&json!({"preview":preview,"expectedFingerprint":p["fingerprint"]})).unwrap();
    assert_eq!(
        fingerprint(&request.prepare(&f.s).unwrap()),
        p["fingerprint"]
    );
    let bad = Request::parse(&json!({"preview":preview,"expectedFingerprint":"forged"})).unwrap();
    assert!(bad.prepare(&f.s).is_err());
    let missing = Request::parse(&json!({"preview":preview})).unwrap();
    assert!(missing.prepare(&f.s).is_err());
    let unresolved=Request::parse(&json!({"preview":{"text":"看过的图片","parser":"dates","timezone":"UTC"},"expectedFingerprint":"x"})).unwrap();
    assert!(unresolved.prepare(&f.s).is_err());
}

#[test]
fn invalid_and_forged_inputs_are_rejected_before_network() {
    let f = F::new();
    for v in [
        json!({"query":{"rankedIds":["attacker"]}}),
        json!({"query":{"projectId":"future"}}),
        json!({"query":{"include":["deleted-tag"]}}),
        json!({"query":{"scope":"invalid"}}),
        json!({"query":{"from":10,"to":5}}),
        json!({"query":{"text":"a".repeat(257)}}),
    ] {
        let r = Request::parse(&v).unwrap();
        assert!(r.prepare(&f.s).is_err(), "{v}");
    }
    assert!(Request::parse(&json!({"query":{},"retrieval":"auto"})).is_err());
    assert!(Request::parse(&json!({"query":{},"plan":{}})).is_err());
}

#[test]
fn normalized_fingerprint_ignores_page_but_binds_execution_options() {
    let a = Query {
        include: vec!["b".into(), "a".into()],
        ..q()
    };
    let b = Query {
        include: vec!["a".into(), "b".into(), "a".into()],
        offset: 99,
        limit: 100,
        ..q()
    };
    assert_eq!(fingerprint(&a), fingerprint(&b));
    assert_ne!(
        fingerprint(&a),
        fingerprint(&Query {
            direction: "asc".into(),
            ..a.clone()
        })
    );
    assert_ne!(
        fingerprint(&a),
        fingerprint(&Query {
            date_basis: "added".into(),
            ..a
        })
    );
    // Embedding services may distinguish US (country) from us (pronoun).
    assert_ne!(
        fingerprint(&Query {
            text: "US".into(),
            ..q()
        }),
        fingerprint(&Query {
            text: "us".into(),
            ..q()
        })
    );
}

#[test]
fn expiry_capacity_and_model_changes_are_enforced() {
    let mut f = F::new();
    let a = f.add("目标.txt", "目标");
    f.cache(&[a]);
    let query = q();
    let control = Control::default();
    let token = control
        .remember(
            &f.s,
            &query,
            &f.s.semantic_config().unwrap(),
            f.hits(&query),
            "legacy",
        )
        .unwrap();
    control
        .sessions
        .lock()
        .unwrap()
        .get_mut(&token)
        .unwrap()
        .created = now() - TTL - 1;
    assert!(control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token,
                ..query.clone()
            }
        )
        .is_err());
    for _ in 0..10 {
        control
            .remember(
                &f.s,
                &query,
                &f.s.semantic_config().unwrap(),
                f.hits(&query),
                "legacy",
            )
            .unwrap();
    }
    assert_eq!(control.sessions.lock().unwrap().len(), 8);
    let token = control
        .remember(
            &f.s,
            &query,
            &f.s.semantic_config().unwrap(),
            f.hits(&query),
            "legacy",
        )
        .unwrap();
    let mut c = f.s.semantic_config().unwrap();
    c.model = "other".into();
    f.s.semantic_save(&json!({"config":c,"consent":true}))
        .unwrap();
    assert!(control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token,
                ..query
            }
        )
        .is_err());
}

#[test]
fn rrf_keeps_exact_name_first_and_never_adds_raw_scores() {
    let local = vec![
        json!({"id":"exact","searchMatch":{"sources":[{"kind":"filename","exact":true}]}}),
        json!({"id":"body"}),
    ];
    let hit = |id: &str, score: f32| Hit {
        id: id.into(),
        stamp: "".into(),
        score,
        snippet: "".into(),
        location: Value::Null,
        start: 0,
    };
    let hits = vec![hit("body", 0.99), hit("extra", 0.98), hit("exact", 0.01)];
    let ids = order(&local, &hits, "rrf");
    assert_eq!(ids, vec!["exact", "body", "extra"]);
    let changed = hits
        .into_iter()
        .map(|mut h| {
            h.score = -1000.;
            h
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, order(&local, &changed, "rrf"));
    assert_eq!(
        order(&local, &changed, "legacy"),
        vec!["exact", "body", "extra"]
    );
}

#[test]
fn scope_precedes_cached_file_limit_and_sample_decoding() {
    let mut f = F::new();
    let target = f.add("目标.txt", "目标");
    f.cache(&[target.clone()]);
    f.s.conn
        .execute("UPDATE files SET favorite=1,added=0 WHERE id=?", [&target])
        .unwrap();
    let file = f.s.file_metadata(&target).unwrap();
    for i in 0..501 {
        let id = format!("outside-{i:04}");
        f.s.conn.execute("INSERT INTO files(id,path,path_key,parent,name,name_key,extension,kind,bytes,modified,added,status,revision,identity) SELECT ?,path||?,path_key||?,parent,name,name_key,extension,kind,bytes,modified,1000,status,revision,identity FROM files WHERE id=?",rusqlite::params![id,i,i,target]).unwrap();
        // Explicit column lists avoid assumptions about cache schema order.
        f.s.conn.execute("INSERT INTO search.docs(id,path,revision,identity,parser,state,body,body_key) VALUES(?,?,?,?,3,'done','目标','目标')",rusqlite::params![id,format!("{}{i}",file.path),file.revision,file.identity]).unwrap();
        f.s.conn.execute("INSERT INTO semantic.samples(file_id,model_key,stamp,slot,start,text,location,chunk_hash,space_id) SELECT ?,model_key,stamp,slot,start,text,location,'invalid',space_id FROM semantic.samples WHERE file_id=?",rusqlite::params![id,target]).unwrap();
    }
    let query = Query {
        scope: "starred".into(),
        ..q()
    };
    assert_eq!(f.hits(&query).len(), 1);
    assert_eq!(f.hits(&query)[0].id, target);
}

#[test]
fn ranking_comparison_records_gains_and_regressions_without_changing_default() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../scripts/search-eval/ranking-contract.json"
    ))
    .unwrap();
    let mut rows = vec![];
    for case in fixture["cases"].as_array().unwrap() {
        let local:Vec<Value>=case["local"].as_array().unwrap().iter().map(|id|json!({"id":id,"searchMatch":{"sources":[{"kind":"filename","exact":case["strong"].as_array().unwrap().contains(id)}]}})).collect();
        let hits: Vec<Hit> = case["semantic"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(rank, id)| Hit {
                id: id.as_str().unwrap().into(),
                score: 1. - rank as f32 * 0.01,
                stamp: String::new(),
                snippet: String::new(),
                location: Value::Null,
                start: 0,
            })
            .collect();
        let legacy = order(&local, &hits, "legacy");
        let rrf = order(&local, &hits, "rrf");
        let expected = case["expected"].as_array().unwrap();
        let mrr = |ids: &[String]| {
            ids.iter()
                .take(10)
                .position(|id| expected.contains(&json!(id)))
                .map_or(0., |i| 1. / (i + 1) as f64)
        };
        let recall = |ids: &[String]| {
            expected
                .iter()
                .filter(|id| ids.iter().take(5).any(|s| json!(s) == **id))
                .count() as f64
                / expected.len() as f64
        };
        for strong in case["strong"].as_array().unwrap() {
            assert!(
                rrf.iter().position(|id| json!(id) == *strong).unwrap()
                    < case["strong"].as_array().unwrap().len()
            );
        }
        rows.push(json!({"id":case["id"],"split":case["split"],"expected":expected,"local":case["local"],"semantic":case["semantic"],"legacy":legacy,"rrf":rrf,"legacyMrrAt10":mrr(&legacy),"rrfMrrAt10":mrr(&rrf),"legacyRecallAt5":recall(&legacy),"rrfRecallAt5":recall(&rrf)}));
    }
    assert!(rows
        .iter()
        .any(|r| r["rrfMrrAt10"].as_f64() > r["legacyMrrAt10"].as_f64()));
    assert!(rows
        .iter()
        .any(|r| r["rrfMrrAt10"].as_f64() < r["legacyMrrAt10"].as_f64()));
    if let Some(path) = std::env::var_os("SHIQIAN_RANKING_REPORT") {
        fs::write(path,serde_json::to_vec_pretty(&json!({"version":1,"fixture":fixture["kind"],"rrf":fixture["rrf"],"default":"legacy","decision":"Keep existing default; synthetic fixtures expose both improvements and regressions. Real semantic holdout quality remains unmeasured.","modelRequests":0,"cases":rows})).unwrap()).unwrap();
    }
}

#[test]
fn semantic_only_pages_and_physical_revision_changes_are_checked() {
    let mut f = F::new();
    let a = f.add("a.txt", "相近");
    let b = f.add("b.txt", "相近");
    f.cache(&[a, b]);
    let query = Query {
        search_mode: "semantic".into(),
        ..q()
    };
    let control = Control::default();
    let token = control
        .remember(
            &f.s,
            &query,
            &f.s.semantic_config().unwrap(),
            f.hits(&query),
            "legacy",
        )
        .unwrap();
    let first = control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token.clone(),
                ..query.clone()
            },
        )
        .unwrap();
    let second = control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token.clone(),
                offset: 1,
                ..query.clone()
            },
        )
        .unwrap();
    assert_eq!(first["hasMore"], true);
    assert_eq!(second["hasMore"], false);
    assert_ne!(first["files"][0]["id"], second["files"][0]["id"]);
    fs::write(f.d.path().join("a.txt"), "原件已修改而主库尚未刷新").unwrap();
    assert!(control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token,
                ..query
            }
        )
        .is_err());
}

#[test]
fn legacy_text_only_session_binds_first_query_without_another_request() {
    let mut f = F::new();
    let a = f.add("目标.txt", "目标");
    f.cache(&[a.clone()]);
    let query = Query {
        search_mode: "semantic".into(),
        kinds: vec!["text".into()],
        ..q()
    };
    let control = Control::default();
    let token = control
        .remember_pending(
            &f.s,
            &f.s.semantic_config().unwrap(),
            &query.text,
            vec![1., 0.],
        )
        .unwrap();
    assert!(control
        .resolve(
            &f.s,
            &Query {
                text: "其他".into(),
                semantic_session: token.clone(),
                ..query.clone()
            }
        )
        .is_err());
    let result = control
        .resolve(
            &f.s,
            &Query {
                semantic_session: token.clone(),
                ..query.clone()
            },
        )
        .unwrap();
    assert_eq!(result["total"], 1);
    assert_eq!(result["files"][0]["id"], a);
    assert_eq!(result["execution"]["modelRequests"], 0);
    assert!(control
        .resolve(
            &f.s,
            &Query {
                kinds: vec!["image".into()],
                semantic_session: token,
                ..query
            }
        )
        .is_err());
}

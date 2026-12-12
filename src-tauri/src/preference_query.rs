//! Internal preference execution with one caller-owned deadline through publication.
use crate::{
    db::Store,
    model::{err, Result},
    preference_rank as rank, preference_signals as signals,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use std::time::Instant;

fn library_matches(shared: &Mutex<Store>, root: &std::path::Path, id: &str) -> bool {
    shared.lock().ok().is_some_and(|store| {
        store.root == root
            && store
                .conn
                .query_row("SELECT value FROM library_meta WHERE key='id'", [], |row| {
                    row.get::<_, String>(0)
                })
                .is_ok_and(|actual| actual == id)
    })
}

pub(crate) struct DetachedOutcome {
    reader: Store,
    pub outcome: Outcome,
    library_id: String,
}
impl DetachedOutcome {
    pub(crate) fn page(
        &self,
        shared: &Mutex<Store>,
        identity: &Identity,
        offset: usize,
        limit: usize,
        request_current: &dyn Fn() -> bool,
        baseline_current: &dyn Fn() -> bool,
    ) -> Result<Vec<String>> {
        let current =
            || request_current() && library_matches(shared, &self.reader.root, &self.library_id);
        self.outcome.page(
            &self.reader,
            identity,
            offset,
            limit,
            &current,
            baseline_current,
        )
    }
}

/// Retain the dedicated connection with its snapshot until the session is discarded.
pub(crate) fn run_detached(
    shared: Arc<Mutex<Store>>,
    request: Request<'_>,
    budget: &Budget<'_>,
    baseline_current: &dyn Fn() -> bool,
) -> Result<DetachedOutcome> {
    budget.check()?;
    let (root, library_id) = {
        let store = shared
            .lock()
            .map_err(|_| err("PREFERENCE_STALE", "资料库锁异常"))?;
        let id: String = store
            .conn
            .query_row("SELECT value FROM library_meta WHERE key='id'", [], |row| {
                row.get(0)
            })
            .map_err(crate::model::sql_err)?;
        (store.root.clone(), id)
    };
    let reader = signals::open_reader(&root, &library_id)?;
    let current = || (budget.request_current)() && library_matches(&shared, &root, &library_id);
    let detached_budget = Budget {
        deadline: budget.deadline,
        request_current: &current,
        now: budget.now,
    };
    let outcome = run(&reader, request, &detached_budget, baseline_current)?;
    Ok(DetachedOutcome {
        reader,
        outcome,
        library_id,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identity(String);

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SignalReference {
    pub name: Option<String>,
    pub target_id: String,
    pub source_id: String,
    pub version: u64,
    pub decision: rank::Decision,
}
#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum Explanation {
    NotEvaluated,
    SourceUpperBound {
        positive_sources: usize,
        omitted: i64,
    },
    Resolved {
        targets: Vec<SignalReference>,
        positive_sources: usize,
        negative_sources: usize,
        unavailable_targets: usize,
        omitted: i64,
    },
}

pub(crate) struct Budget<'a> {
    deadline: Instant,
    request_current: &'a dyn Fn() -> bool,
    now: &'a dyn Fn() -> Instant,
}
impl<'a> Budget<'a> {
    pub(crate) fn new(deadline: Instant, request_current: &'a dyn Fn() -> bool) -> Self {
        Self {
            deadline,
            request_current,
            now: &Instant::now,
        }
    }
    fn check_request(&self) -> Result<()> {
        if !(self.request_current)() {
            return Err(err("PREFERENCE_CANCELLED", "查询请求已失效"));
        }
        Ok(())
    }
    fn check(&self) -> Result<()> {
        self.check_request()?;
        if (self.now)() >= self.deadline {
            return Err(err("PREFERENCE_BUDGET", "偏好计算预算耗尽"));
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", content = "reason", rename_all = "snake_case")]
pub(crate) enum Fallback {
    BudgetExpired,
    Ranking(rank::Reason),
}
pub(crate) struct Outcome {
    pub ids: Vec<String>,
    pub fallback: Option<Fallback>,
    pub identity: Identity,
    pub explanation: Explanation,
    signals: Option<signals::RankingSignals>,
}
impl Outcome {
    /// The host must guard its session insertion with the same request generation.
    pub(crate) fn page(
        &self,
        store: &Store,
        identity: &Identity,
        offset: usize,
        limit: usize,
        request_current: &dyn Fn() -> bool,
        baseline_current: &dyn Fn() -> bool,
    ) -> Result<Vec<String>> {
        if identity != &self.identity {
            return Err(err("PREFERENCE_STALE", "偏好查询条件已变化"));
        }
        if limit == 0 || limit > 100 || offset > self.ids.len() {
            return Err(err("INVALID_INPUT", "分页范围无效"));
        }
        if !request_current() {
            return Err(err("PREFERENCE_CANCELLED", "查询请求已失效"));
        }
        if !baseline_current() {
            return Err(err("PREFERENCE_STALE", "普通查询快照已变化"));
        }
        if let Some(signals) = &self.signals {
            signals.validate_while(store, request_current)?;
        }
        if !request_current() {
            return Err(err("PREFERENCE_CANCELLED", "查询请求已失效"));
        }
        Ok(self.ids.iter().skip(offset).take(limit).cloned().collect())
    }
}
pub(crate) struct Request<'a> {
    /// Fingerprint of the already validated ordinary query, supplied by its host.
    pub query_fingerprint: &'a str,
    pub algorithm: rank::Algorithm,
    pub context: &'a rank::Context,
    pub space: &'a rank::Space,
    pub candidates: &'a [rank::Candidate],
}
impl Request<'_> {
    pub(crate) fn identity(&self, store: &Store) -> Identity {
        let scope = match &self.context.scope {
            rank::Scope::Library => json!(["library"]),
            rank::Scope::Project(id) => json!(["project", id]),
        };
        let dimension = match self.context.dimension {
            rank::Dimension::Overall => "overall",
            rank::Dimension::Space => "space",
            rank::Dimension::Shelter => "shelter",
            rank::Dimension::Materials => "materials",
            rank::Dimension::Conditions => "conditions",
        };
        let candidates: Vec<_> = self
            .candidates
            .iter()
            .map(|candidate| {
                let vector = candidate.vector.as_ref().map(|v| {
                    json!([
                        v.space,
                        v.values
                            .iter()
                            .map(|value| value.to_bits())
                            .collect::<Vec<_>>()
                    ])
                });
                json!([candidate.id, candidate.pinned, vector])
            })
            .collect();
        let bytes = serde_json::to_vec(&json!([
            "preference-query-v1",
            self.query_fingerprint,
            true,
            "continue",
            store.root,
            scope,
            self.context.scene,
            dimension,
            self.context.scope_version,
            self.space.id,
            self.space.dimensions,
            self.algorithm.id(),
            candidates
        ]))
        .unwrap();
        Identity(format!("{:x}", Sha256::digest(bytes)))
    }
}

pub(crate) fn run(
    store: &Store,
    request: Request<'_>,
    budget: &Budget<'_>,
    baseline_current: &dyn Fn() -> bool,
) -> Result<Outcome> {
    if request.query_fingerprint.is_empty() || request.query_fingerprint.len() > 1024 {
        return Err(err("INVALID_INPUT", "普通查询身份无效"));
    }
    let baseline = rank::rank(
        false,
        rank::Mode::Continue,
        request.context,
        request.space,
        request.candidates,
        &[],
    )
    .map_err(|e| err("INVALID_INPUT", e))?
    .ids;
    let identity = request.identity(store);
    let work = || -> Result<Outcome> {
        budget.check()?;
        let plan = signals::collect(
            store,
            request.context.scope.clone(),
            &request.context.scene,
            request.context.dimension.clone(),
        )?;
        if plan.context != *request.context {
            return Err(err("PREFERENCE_STALE", "偏好范围版本已变化"));
        }
        let resolved = signals::resolve_for_ranking_while(store, plan, &|| budget.check().is_ok())?;
        let outcome = match &resolved {
            signals::RankingSignals::InsufficientSources(plan) => Outcome {
                ids: baseline.clone(),
                fallback: Some(Fallback::Ranking(rank::Reason::InsufficientSources)),
                signals: None,
                identity: identity.clone(),
                explanation: Explanation::SourceUpperBound {
                    positive_sources: plan.possible_positive_sources(),
                    omitted: plan.omitted,
                },
            },
            signals::RankingSignals::Resolved(snapshot) => {
                // The caller's context must still match the newly collected scope version.
                if snapshot.context != *request.context {
                    return Err(err("PREFERENCE_STALE", "偏好范围版本已变化"));
                }
                budget.check()?;
                let ranked = rank::rank_with_algorithm(
                    request.algorithm,
                    true,
                    rank::Mode::Continue,
                    request.context,
                    request.space,
                    request.candidates,
                    &snapshot.signals,
                )
                .map_err(|e| err("INVALID_INPUT", e))?;
                Outcome {
                    ids: ranked.ids,
                    fallback: ranked.reason.map(Fallback::Ranking),
                    signals: None,
                    identity: identity.clone(),
                    explanation: Explanation::Resolved {
                        targets: snapshot
                            .signals
                            .iter()
                            .filter(|signal| signal.vector.is_some())
                            .map(|signal| SignalReference {
                                name: store
                                    .file_metadata(&signal.source_id)
                                    .ok()
                                    .map(|file| file.name),
                                target_id: signal.target_id.clone(),
                                source_id: signal.source_id.clone(),
                                version: signal.version,
                                decision: signal.decision,
                            })
                            .collect(),
                        positive_sources: ranked.positive_sources,
                        negative_sources: ranked.negative_sources,
                        unavailable_targets: snapshot.skipped.len(),
                        omitted: snapshot.omitted,
                    },
                }
            }
        };
        resolved.validate_while(store, &|| budget.check().is_ok())?;
        budget.check()?;
        Ok(Outcome {
            signals: Some(resolved),
            ..outcome
        })
    };
    let result = work();
    budget.check_request()?;
    if !baseline_current() {
        return Err(err("PREFERENCE_STALE", "普通查询快照已变化"));
    }
    budget.check_request()?;
    // Recheck after baseline validation, which may itself consume the remaining budget.
    if (budget.now)() >= budget.deadline {
        return Ok(Outcome {
            ids: baseline,
            fallback: Some(Fallback::BudgetExpired),
            signals: None,
            identity: identity.clone(),
            explanation: Explanation::NotEvaluated,
        });
    }
    let outcome = result?;
    if let Some(signals) = &outcome.signals {
        let validated = signals.validate_while(store, &|| budget.check().is_ok());
        budget.check_request()?;
        if (budget.now)() >= budget.deadline {
            return Ok(Outcome {
                ids: baseline,
                fallback: Some(Fallback::BudgetExpired),
                signals: None,
                identity,
                explanation: Explanation::NotEvaluated,
            });
        }
        validated?;
    }
    Ok(outcome)
}

#[cfg(test)]
#[path = "preference_query_tests.rs"]
mod tests;

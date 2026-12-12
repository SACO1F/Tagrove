//! F02 experimental pure core. No database, model execution, or production query route.
use std::collections::{BTreeMap, BTreeSet};
pub(crate) const ALGORITHM: &str = "preference-rank-dev-v1";
pub(crate) const TOP5_ALGORITHM: &str = "preference-top5-guard-dev-v1";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Algorithm {
    #[default]
    #[serde(rename = "preference-rank-dev-v1")]
    Current,
    #[serde(rename = "preference-top5-guard-dev-v1")]
    Top5Guard,
}
impl Algorithm {
    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Current => ALGORITHM,
            Self::Top5Guard => TOP5_ALGORITHM,
        }
    }
}
pub(crate) const MIN_POSITIVE_SOURCES: usize = 3;
const MAX: usize = 50;
const SHIFT: usize = 3;
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Library,
    Project(String),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Dimension {
    Overall,
    Space,
    Shelter,
    Materials,
    Conditions,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Context {
    pub scope: Scope,
    pub scene: String,
    pub dimension: Dimension,
    pub scope_version: u64,
}
#[derive(Clone, Debug)]
pub(crate) struct Space {
    pub id: String,
    pub dimensions: usize,
}
#[derive(Clone, Debug)]
pub(crate) struct Vector {
    pub space: String,
    pub values: Vec<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    Liked,
    Unsuitable,
}
#[derive(Clone, Debug)]
pub(crate) struct Signal {
    pub context: Context,
    pub target_id: String,
    pub source_id: String,
    pub source_stamp: String,
    pub version: u64,
    pub current: bool,
    pub decision: Decision,
    pub vector: Option<Vector>,
}
#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub id: String,
    pub pinned: bool,
    pub vector: Option<Vector>,
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum Mode {
    Continue,
    Diverge,
    Cross,
}
#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Reason {
    Disabled,
    InsufficientSources,
    InvalidVector,
    IncompatibleSpace,
    DegenerateCentroid,
    ModeNotReady,
    Unchanged,
}
#[derive(Debug)]
pub(crate) struct Outcome {
    pub ids: Vec<String>,
    pub reason: Option<Reason>,
    pub positive_sources: usize,
    pub negative_sources: usize,
    pub skipped: usize,
}
fn text(s: &str) -> bool {
    !s.is_empty() && s.len() <= 1024
}
fn normalize(v: Vec<f64>) -> Option<Vec<f64>> {
    let norm = v.iter().map(|x| x * x).sum::<f64>().sqrt();
    if !norm.is_finite() || norm < 1e-8 {
        None
    } else {
        Some(v.into_iter().map(|x| x / norm).collect())
    }
}
fn check(space: &Space, v: &Vector) -> std::result::Result<(), Reason> {
    if v.space != space.id {
        return Err(Reason::IncompatibleSpace);
    }
    let norm = v.values.iter().map(|x| x * x).sum::<f64>();
    if v.values.len() != space.dimensions
        || !v.values.iter().all(|x| x.is_finite())
        || (norm - 1.).abs() > 0.0002
    {
        return Err(Reason::InvalidVector);
    }
    Ok(())
}
fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| x * y)
        .sum::<f64>()
        .clamp(-1., 1.)
}
fn centroid(groups: &BTreeMap<String, Vec<Vec<f64>>>, dimensions: usize) -> Option<Vec<f64>> {
    let mut total = vec![0.; dimensions];
    for values in groups.values() {
        let mut sum = vec![0.; dimensions];
        for v in values {
            for (s, x) in sum.iter_mut().zip(v) {
                *s += x;
            }
        }
        let representative = normalize(sum)?;
        for (s, x) in total.iter_mut().zip(representative) {
            *s += x;
        }
    }
    normalize(total)
}
/// Input vectors are already admitted by a future host adapter. This checks numeric
/// and identity contracts only, and never grants source or execution authorization.
fn rank_inner(
    enabled: bool,
    mode: Mode,
    context: &Context,
    space: &Space,
    candidates: &[Candidate],
    signals: &[Signal],
    weight: f64,
    protect_top5: bool,
) -> std::result::Result<Outcome, &'static str> {
    if !weight.is_finite() || !(0.0..=0.25).contains(&weight) {
        return Err("invalid experimental weight");
    }
    if candidates.len() > MAX
        || candidates.iter().any(|c| !text(&c.id))
        || candidates
            .iter()
            .map(|c| &c.id)
            .collect::<BTreeSet<_>>()
            .len()
            != candidates.len()
    {
        return Err("invalid candidates");
    }
    let mut result = Outcome {
        ids: candidates.iter().map(|c| c.id.clone()).collect(),
        reason: None,
        positive_sources: 0,
        negative_sources: 0,
        skipped: 0,
    };
    // Disabled means no vector, context, or feedback work and exactly the baseline order.
    if !enabled {
        result.reason = Some(Reason::Disabled);
        return Ok(result);
    }
    if context.scene.trim() != context.scene
        || !(1..=64).contains(&context.scene.chars().count())
        || context.scope_version == 0
        || matches!(&context.scope,Scope::Project(id) if !text(id))
        || !text(&space.id)
        || !(1..=4096).contains(&space.dimensions)
        || signals.len() > MAX
    {
        return Err("invalid preference context or budget");
    }
    if !matches!(mode, Mode::Continue) {
        result.reason = Some(Reason::ModeNotReady);
        return Ok(result);
    }
    let mut targets = BTreeSet::new();
    let mut stamps = BTreeMap::new();
    let mut positive: BTreeMap<String, Vec<Vec<f64>>> = BTreeMap::new();
    let mut negative = positive.clone();
    // Stable input-independent accumulation, including multiple regions of one file.
    let mut sorted: Vec<_> = signals.iter().collect();
    sorted.sort_by(|a, b| a.target_id.cmp(&b.target_id));
    for signal in sorted {
        if signal.context != *context
            || signal.version == 0
            || !text(&signal.target_id)
            || !text(&signal.source_id)
            || !text(&signal.source_stamp)
            || !targets.insert(&signal.target_id)
        {
            return Err("mixed context or duplicate/invalid feedback identity");
        }
        if !signal.current || signal.vector.is_none() {
            result.skipped += 1;
            continue;
        }
        if stamps
            .insert(&signal.source_id, &signal.source_stamp)
            .is_some_and(|old| old != &signal.source_stamp)
        {
            return Err("mixed source revisions");
        }
        let v = signal.vector.as_ref().unwrap();
        if let Err(reason) = check(space, v) {
            result.reason = Some(reason);
            return Ok(result);
        }
        let groups = if signal.decision == Decision::Liked {
            &mut positive
        } else {
            &mut negative
        };
        groups
            .entry(signal.source_id.clone())
            .or_default()
            .push(v.values.clone());
    }
    result.positive_sources = positive.len();
    result.negative_sources = negative.len();
    if positive.len() < MIN_POSITIVE_SOURCES {
        result.reason = Some(Reason::InsufficientSources);
        return Ok(result);
    }
    let Some(pos) = centroid(&positive, space.dimensions) else {
        result.reason = Some(Reason::DegenerateCentroid);
        return Ok(result);
    };
    let neg = if negative.is_empty() {
        None
    } else {
        match centroid(&negative, space.dimensions) {
            Some(v) => Some(v),
            None => {
                result.reason = Some(Reason::DegenerateCentroid);
                return Ok(result);
            }
        }
    };
    for c in candidates {
        if let Some(v) = &c.vector {
            if let Err(reason) = check(space, v) {
                result.reason = Some(reason);
                return Ok(result);
            }
        }
    }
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
        let vectors: Vec<_> = candidates[start..end]
            .iter()
            .map(|c| &c.vector.as_ref().unwrap().values)
            .collect();
        let scores: Vec<_> = vectors
            .iter()
            .map(|v| dot(v, &pos) - 0.5 * neg.as_ref().map_or(0., |n| dot(v, n)))
            .collect();
        let mut preference: Vec<_> = (0..vectors.len()).collect();
        preference.sort_by(|a, b| scores[*b].total_cmp(&scores[*a]).then(a.cmp(b)));
        let mut ranks = vec![0; vectors.len()];
        for (rank, i) in preference.into_iter().enumerate() {
            ranks[i] = rank;
        }
        let utilities: Vec<_> = (0..vectors.len())
            .map(|i| (1.0 - weight) * i as f64 + weight * ranks[i] as f64)
            .collect();
        // Keep baseline top-five membership, even when a pinned entry splits the segment.
        let split = 5usize.saturating_sub(start).min(utilities.len());
        let order = if protect_top5 && split > 0 && split < utilities.len() {
            bounded_order(&utilities[..split])
                .into_iter()
                .chain(
                    bounded_order(&utilities[split..])
                        .into_iter()
                        .map(|i| i + split),
                )
                .collect::<Vec<_>>()
        } else {
            bounded_order(&utilities)
        };
        for (j, i) in order.into_iter().enumerate() {
            result.ids[start + j] = candidates[start + i].id.clone();
        }
        start = end;
    }
    if result.ids.iter().zip(candidates).all(|(id, c)| id == &c.id) {
        result.reason = Some(Reason::Unchanged);
    }
    Ok(result)
}
fn bounded_order(utilities: &[f64]) -> Vec<usize> {
    let mut remaining: BTreeSet<_> = (0..utilities.len()).collect();
    let mut order = Vec::new();
    for j in 0..utilities.len() {
        let first = *remaining.first().unwrap();
        let chosen = if first.saturating_add(SHIFT) <= j {
            first
        } else {
            *remaining
                .iter()
                .filter(|i| **i <= j + SHIFT)
                .min_by(|a, b| utilities[**a].total_cmp(&utilities[**b]).then(a.cmp(b)))
                .unwrap()
        };
        remaining.remove(&chosen);
        order.push(chosen);
    }
    order
}
#[cfg(test)]
#[path = "preference_rank_tests.rs"]
mod tests;

pub(crate) fn rank(
    enabled: bool,
    mode: Mode,
    context: &Context,
    space: &Space,
    candidates: &[Candidate],
    signals: &[Signal],
) -> std::result::Result<Outcome, &'static str> {
    rank_inner(
        enabled, mode, context, space, candidates, signals, 0.1, false,
    )
}
pub(crate) fn rank_with_algorithm(
    algorithm: Algorithm,
    enabled: bool,
    mode: Mode,
    context: &Context,
    space: &Space,
    candidates: &[Candidate],
    signals: &[Signal],
) -> std::result::Result<Outcome, &'static str> {
    match algorithm {
        Algorithm::Current => rank(enabled, mode, context, space, candidates, signals),
        Algorithm::Top5Guard => rank_inner(
            enabled, mode, context, space, candidates, signals, 0.2, true,
        ),
    }
}
#[cfg(test)]
pub(crate) fn experiment(
    weight: f64,
    context: &Context,
    space: &Space,
    candidates: &[Candidate],
    signals: &[Signal],
) -> std::result::Result<Outcome, &'static str> {
    rank_inner(
        true,
        Mode::Continue,
        context,
        space,
        candidates,
        signals,
        weight,
        false,
    )
}
#[cfg(test)]
#[path = "preference_experiment_tests.rs"]
mod experiment_tests;

#[cfg(test)]
#[path = "preference_explore_experiment.rs"]
mod explore_experiment;

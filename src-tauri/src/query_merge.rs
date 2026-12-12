//! Lossless intersections for conditions expressible by the current Query.
use crate::{
    model::{Query, Tag},
    query_plan::*,
};

fn issue(plan: &mut QueryPlan, reason: &str) {
    plan.unresolved.push(Unresolved {
        text: "当前筛选与新条件".into(),
        reason: reason.into(),
    });
}
fn union(a: &[String], b: &[String]) -> Vec<String> {
    let mut out = a.to_vec();
    for v in b {
        if !out.contains(v) {
            out.push(v.clone());
        }
    }
    out
}
pub fn merge(mut incoming: QueryPlan, base: &Query, tags: &[Tag]) -> QueryPlan {
    let old = QueryPlan::from_legacy(base);
    if !["", "modified", "added", "viewed"].contains(&base.date_basis.as_str())
        || !["", "metadata", "content", "unified", "semantic"].contains(&base.search_mode.as_str())
        || base
            .kinds
            .iter()
            .any(|v| !["image", "pdf", "text", "office", "other", "web"].contains(&v.as_str()))
    {
        issue(&mut incoming, "merge_filter_unsupported");
    }
    if !base.semantic_session.is_empty()
        || base.search_mode == "semantic"
        || base.ranked_ids.is_some()
        || base.supplemental_ids.is_some()
    {
        issue(&mut incoming, "merge_semantic_session");
    }
    if old
        .constraints
        .date
        .as_ref()
        .is_some_and(|d| crate::query_dates::timezone(&d.timezone).is_err())
    {
        issue(&mut incoming, "merge_date_basis_conflict");
    }
    let mut c = old.constraints.clone();
    let n = &incoming.constraints;
    let mut failures = vec![];
    if !n.kinds.is_empty() {
        if c.kinds.is_empty() {
            c.kinds = n.kinds.clone();
        } else {
            c.kinds.retain(|k| n.kinds.contains(k));
            if c.kinds.is_empty() {
                failures.push("merge_kind_conflict");
            }
        }
    }
    if n.scope != "all" && !n.scope.is_empty() {
        if !c.scope.is_empty() && c.scope != "all" && c.scope != n.scope {
            failures.push("merge_scope_conflict");
        } else {
            c.scope = n.scope.clone();
        }
    }
    if !c.include_tag_ids.is_empty()
        && c.tag_mode == "any"
        && c.include_tag_ids.len() > 1
        && !n.include_tag_ids.is_empty()
    {
        failures.push("merge_tag_logic");
    } else if !n.include_tag_ids.is_empty() {
        c.tag_mode = "all".into();
    }
    c.include_tag_ids = union(&c.include_tag_ids, &n.include_tag_ids);
    c.exclude_tag_ids = union(&c.exclude_tag_ids, &n.exclude_tag_ids);
    if c.include_tag_ids
        .iter()
        .any(|id| c.exclude_tag_ids.contains(id))
    {
        failures.push("tag_conflict");
    }
    if c.include_tag_ids
        .iter()
        .chain(&c.exclude_tag_ids)
        .any(|id| !tags.iter().any(|t| t.id == *id))
    {
        failures.push("merge_tag_missing");
    }
    match (&mut c.date, &n.date) {
        (Some(a), Some(b)) => {
            if a.basis != b.basis {
                failures.push("merge_date_basis_conflict");
            } else {
                a.from = match (a.from, b.from) {
                    (Some(a), Some(b)) => Some(a.max(b)),
                    (a, b) => a.or(b),
                };
                a.to_exclusive = match (a.to_exclusive, b.to_exclusive) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
                a.timezone = b.timezone.clone();
                if a.from.zip(a.to_exclusive).is_some_and(|(a, b)| a >= b) {
                    failures.push("merge_date_empty");
                }
            }
        }
        (None, Some(b)) => c.date = Some(b.clone()),
        _ => {}
    }
    if !base.text.trim().is_empty()
        && !incoming.semantic_text.trim().is_empty()
        && base.text != incoming.semantic_text
    {
        failures.push("merge_text_conflict");
    }
    if incoming.semantic_text.is_empty() {
        incoming.semantic_text = base.text.clone();
    }
    if c.date
        .as_ref()
        .is_some_and(|d| d.from.zip(d.to_exclusive).is_some_and(|(a, b)| a >= b))
        && !failures.contains(&"merge_date_empty")
    {
        failures.push("merge_date_empty");
    }
    incoming.constraints = c;
    if base.search_mode == "content" || base.search_mode == "metadata" {
        incoming.options.search_mode = base.search_mode.clone();
    }
    incoming.options.search_scope = base.search_scope.clone();
    incoming.options.offset = 0;
    incoming.options.limit = base.limit;
    incoming.options.sort = base.sort.clone();
    incoming.options.direction = base.direction.clone();
    for reason in failures {
        issue(&mut incoming, reason);
    }
    incoming
}

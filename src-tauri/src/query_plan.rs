//! Versioned public-query DTO and compatibility adapter. Parsing is separate;
//! client-supplied plans are never an executable API input.
use crate::model::{err, Query, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct PlanVersion;
impl TryFrom<u8> for PlanVersion {
    type Error = &'static str;
    fn try_from(value: u8) -> std::result::Result<Self, Self::Error> {
        if value == 1 {
            Ok(Self)
        } else {
            Err("Unsupported QueryPlan version")
        }
    }
}
impl From<PlanVersion> for u8 {
    fn from(_: PlanVersion) -> Self {
        1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DateBasis {
    Modified,
    Added,
    Viewed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DateConstraint {
    pub basis: DateBasis,
    // Legacy queries support either bound independently. Do not invent an endpoint.
    pub from: Option<i64>,
    pub to_exclusive: Option<i64>,
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Constraints {
    pub scope: String,
    pub kinds: Vec<String>,
    pub include_tag_ids: Vec<String>,
    pub exclude_tag_ids: Vec<String>,
    pub tag_mode: String,
    pub status: String,
    pub directory: String,
    pub recursive: bool,
    pub source_host: String,
    pub capture_kind: String,
    pub project_id: Option<String>,
    pub date: Option<DateConstraint>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryOptions {
    pub search_mode: String,
    pub search_scope: String,
    // Opaque identifier only; the existing query API still resolves it server-side.
    pub semantic_session: String,
    pub sort: String,
    pub direction: String,
    pub offset: usize,
    pub limit: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Retrieval {
    Local,
    Supplement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interpretation {
    LegacyQuery,
    LegacyRules,
    SpanRules,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RemainderStatus {
    Preserved,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InterpretedSpan {
    // Half-open UTF-16 code units, matching JS String indices.
    pub start: usize,
    pub end: usize,
    pub rule: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Unresolved {
    pub text: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QueryPlan {
    pub version: PlanVersion,
    pub raw_text: String,
    pub constraints: Constraints,
    pub semantic_text: String,
    pub interpreted_spans: Vec<InterpretedSpan>,
    pub unresolved: Vec<Unresolved>,
    pub retrieval: Retrieval,
    pub options: QueryOptions,
    pub interpretation: Interpretation,
    pub remainder_status: RemainderStatus,
}

impl QueryPlan {
    pub fn from_legacy(q: &Query) -> Self {
        Self {
            version: PlanVersion,
            raw_text: q.text.clone(),
            constraints: Constraints {
                scope: q.scope.clone(),
                kinds: q.kinds.clone(),
                include_tag_ids: q.include.clone(),
                exclude_tag_ids: q.exclude.clone(),
                tag_mode: q.mode.clone(),
                status: q.status.clone(),
                directory: q.directory.clone(),
                recursive: q.recursive,
                source_host: q.source_host.clone(),
                capture_kind: q.capture_kind.clone(),
                project_id: None,
                date: (q.from.is_some() || q.to.is_some() || q.date_basis == "viewed").then(|| {
                    DateConstraint {
                        basis: match q.date_basis.as_str() {
                            "" | "modified" => DateBasis::Modified,
                            "added" => DateBasis::Added,
                            _ => DateBasis::Viewed,
                        },
                        from: q.from,
                        to_exclusive: q.to,
                        // These are already absolute UTC milliseconds, not parsed local dates.
                        timezone: if q.date_timezone.is_empty() {
                            "UTC".into()
                        } else {
                            q.date_timezone.clone()
                        },
                    }
                }),
            },
            semantic_text: q.text.clone(),
            interpreted_spans: vec![],
            unresolved: vec![],
            retrieval: if q.search_mode == "semantic"
                || (q.search_mode == "unified" && !q.semantic_session.is_empty())
            {
                Retrieval::Supplement
            } else {
                Retrieval::Local
            },
            options: QueryOptions {
                search_mode: q.search_mode.clone(),
                search_scope: q.search_scope.clone(),
                semantic_session: q.semantic_session.clone(),
                sort: q.sort.clone(),
                direction: q.direction.clone(),
                offset: q.offset,
                limit: q.limit,
            },
            interpretation: Interpretation::LegacyQuery,
            remainder_status: RemainderStatus::Preserved,
        }
    }

    pub fn from_legacy_rules(q: &Query, raw_text: &str) -> Self {
        let mut plan = Self::from_legacy(q);
        plan.raw_text = raw_text.into();
        plan.interpretation = Interpretation::LegacyRules;
        // The old parser cannot tell us which text was consumed. Empty semanticText
        // means no free-text query will run, not that all original text was understood.
        plan.remainder_status = RemainderStatus::Unavailable;
        plan
    }

    /// Compatibility utility, not an API execution path. Preserve public Query
    /// fields exactly; internal ranked/supplemental IDs never cross this boundary.
    pub fn to_legacy(&self) -> Result<Query> {
        if self.constraints.project_id.is_some() || !self.unresolved.is_empty() {
            return Err(err(
                "QUERY_PLAN_UNSUPPORTED",
                "此计划包含尚不能执行的项目或未解决条件",
            ));
        }
        let options = &self.options;
        if let Some(date) = &self.constraints.date {
            crate::query_dates::timezone(&date.timezone)?;
        }
        let retrieval = if options.search_mode == "semantic"
            || (options.search_mode == "unified" && !options.semantic_session.is_empty())
        {
            Retrieval::Supplement
        } else {
            Retrieval::Local
        };
        if self.retrieval != retrieval {
            return Err(err(
                "QUERY_PLAN_UNSUPPORTED",
                "检索方式与旧查询模式不一致，请重新生成预览",
            ));
        }
        let c = &self.constraints;
        Ok(Query {
            scope: c.scope.clone(),
            text: self.semantic_text.clone(),
            search_mode: options.search_mode.clone(),
            search_scope: options.search_scope.clone(),
            semantic_session: options.semantic_session.clone(),
            include: c.include_tag_ids.clone(),
            exclude: c.exclude_tag_ids.clone(),
            mode: c.tag_mode.clone(),
            kinds: c.kinds.clone(),
            status: c.status.clone(),
            directory: c.directory.clone(),
            source_host: c.source_host.clone(),
            capture_kind: c.capture_kind.clone(),
            recursive: c.recursive,
            from: c.date.as_ref().and_then(|d| d.from),
            to: c.date.as_ref().and_then(|d| d.to_exclusive),
            date_basis: if c.date.as_ref().is_some_and(|d| d.basis == DateBasis::Added) {
                "added".into()
            } else if c
                .date
                .as_ref()
                .is_some_and(|d| d.basis == DateBasis::Viewed)
            {
                "viewed".into()
            } else {
                String::new()
            },
            date_timezone: c
                .date
                .as_ref()
                .filter(|d| d.timezone != "UTC")
                .map(|d| d.timezone.clone())
                .unwrap_or_default(),
            sort: options.sort.clone(),
            direction: options.direction.clone(),
            offset: options.offset,
            limit: options.limit,
            ..Default::default()
        })
    }
}

/// Structured branch of search.plan. Natural-language requests are handled by
/// Store::parsed_query_preview using the same DTO and no model calls.
pub fn preview(payload: &serde_json::Value) -> Result<serde_json::Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        query: Query,
    }
    if payload.to_string().len() > 65_536 {
        return Err(err("INVALID_INPUT", "查询预览超出大小限制"));
    }
    let request: Request =
        serde_json::from_value(payload.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    crate::filter_spec::FilterSpec::compile(&request.query)?;
    serde_json::to_value(QueryPlan::from_legacy(&request.query))
        .map_err(|e| err("INVALID_INPUT", e))
}

#[cfg(test)]
#[path = "query_plan_tests.rs"]
mod tests;

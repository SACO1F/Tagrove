//! Validated execution, shared range and bounded, version-bound candidate sessions.
use crate::{
    db::Store,
    filter_spec::FilterSpec,
    model::*,
    semantic::{Config, Hit},
};
use rusqlite::params_from_iter;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
};

pub const MAX_CANDIDATES: usize = 10_000;
const TTL: i64 = 600_000;

pub fn fingerprint(q: &Query) -> String {
    let mut q = q.clone();
    q.offset = 0;
    q.limit = 0;
    q.semantic_session.clear();
    q.text = q.text.trim().into();
    for values in [&mut q.include, &mut q.exclude, &mut q.kinds] {
        values.sort();
        values.dedup();
    }
    // Default spellings have identical execution semantics.
    if q.scope.is_empty() {
        q.scope = "all".into();
    }
    if q.mode.is_empty() {
        q.mode = "all".into();
    }
    if q.search_mode.is_empty() {
        q.search_mode = "metadata".into();
    }
    if q.search_scope.is_empty() {
        q.search_scope = "all".into();
    }
    if q.date_basis.is_empty() {
        q.date_basis = "modified".into();
    }
    if q.date_timezone.is_empty() {
        q.date_timezone = "UTC".into();
    }
    if q.direction.is_empty() {
        q.direction = "desc".into();
    }
    if q.sort.is_empty() {
        q.sort = "added".into();
    }
    hash(&serde_json::to_string(&q).expect("Query is serializable"))
}
fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// Same-connection writes plus other-connection commits in all three databases.
/// Conservative invalidation is intentional; these are not persisted versions.
pub fn data_stamp(s: &Store) -> Result<String> {
    let mut values = vec![
        s.root.to_string_lossy().to_string(),
        s.conn.total_changes().to_string(),
    ];
    for schema in ["main", "search", "semantic", "ocrcache"] {
        let v: i64 = s
            .conn
            .query_row(&format!("PRAGMA {schema}.data_version"), [], |r| r.get(0))
            .map_err(sql_err)?;
        values.push(v.to_string());
    }
    for schema in ["search", "semantic"] {
        let generation: i64 = s
            .conn
            .query_row(
                &format!("SELECT generation FROM {schema}.control WHERE id=1"),
                [],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        values.push(generation.to_string());
    }
    Ok(hash(&values.join("\n")))
}

pub fn validate(s: &Store, q: &Query) -> Result<()> {
    if q.text.chars().count() > 256
        || q.directory.len() > 4096
        || q.source_host.len() > 512
        || q.include.len() + q.exclude.len() > 100
        || q.kinds.len() > 6
        || q.include.iter().chain(&q.exclude).any(|v| v.len() > 128)
        || !["", "all", "recent", "inbox", "starred", "unavailable"].contains(&q.scope.as_str())
        || !["", "all", "any"].contains(&q.mode.as_str())
        || !["", "metadata", "content", "unified", "semantic"].contains(&q.search_mode.as_str())
        || !["", "all", "name", "body"].contains(&q.search_scope.as_str())
        || !["", "available", "missing", "offline", "inaccessible"].contains(&q.status.as_str())
        || !["", "added", "name", "modified", "size", "relevance"].contains(&q.sort.as_str())
        || !["", "asc", "desc"].contains(&q.direction.as_str())
        || q.kinds
            .iter()
            .any(|k| !["image", "pdf", "text", "office", "other", "web"].contains(&k.as_str()))
        || q.from.zip(q.to).is_some_and(|(a, b)| a >= b)
        || q.ranked_ids.is_some()
        || q.supplemental_ids.is_some()
    {
        return Err(err("INVALID_FILTER", "查询条件无效或超出限制"));
    }
    FilterSpec::compile(q)?;
    for tag in q.include.iter().chain(&q.exclude) {
        let exists: bool = s
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM tags WHERE id=?)", [tag], |r| {
                r.get(0)
            })
            .map_err(sql_err)?;
        if !exists {
            return Err(err("FILTER_CHANGED", "标签已变化，请重新预览"));
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub query: Option<Value>,
    pub preview: Option<Value>,
    pub expected_fingerprint: Option<String>,
    #[serde(default = "local")]
    pub retrieval: String,
    #[serde(default = "legacy")]
    pub ranking: String,
}
fn local() -> String {
    "local".into()
}
fn legacy() -> String {
    "legacy".into()
}
impl Request {
    pub fn parse(v: &Value) -> Result<Self> {
        if v.to_string().len() > 65_536 {
            return Err(err("INVALID_INPUT", "查询请求超出大小限制"));
        }
        let r: Self = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if r.query.is_some() == r.preview.is_some()
            || !["local", "supplement"].contains(&r.retrieval.as_str())
            || !["legacy", "rrf"].contains(&r.ranking.as_str())
        {
            return Err(err(
                "INVALID_INPUT",
                "请提供查询或预览，并明确检索与排名方式",
            ));
        }
        Ok(r)
    }
    pub fn prepare(&self, s: &Store) -> Result<Query> {
        let q: Query = if let Some(v) = &self.query {
            let allowed = [
                "scope",
                "text",
                "searchMode",
                "searchScope",
                "semanticSession",
                "include",
                "exclude",
                "mode",
                "kinds",
                "status",
                "directory",
                "sourceHost",
                "captureKind",
                "recursive",
                "from",
                "to",
                "dateBasis",
                "dateTimezone",
                "sort",
                "direction",
                "offset",
                "limit",
            ];
            if !v.is_object()
                || v.as_object()
                    .unwrap()
                    .keys()
                    .any(|k| !allowed.contains(&k.as_str()))
            {
                return Err(err("INVALID_INPUT", "查询含有不支持的字段"));
            }
            serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?
        } else {
            if self.expected_fingerprint.is_none() {
                return Err(err("FILTER_CHANGED", "缺少预览指纹，请重新解析"));
            }
            let preview = s.parsed_query_preview(self.preview.as_ref().unwrap())?;
            if preview["query"].is_null() {
                return Err(err("QUERY_PLAN_UNSUPPORTED", "预览仍有未解决条件"));
            }
            serde_json::from_value(preview["query"].clone()).map_err(|e| err("INVALID_INPUT", e))?
        };
        validate(s, &q)?;
        if self
            .expected_fingerprint
            .as_ref()
            .is_some_and(|expected| *expected != fingerprint(&q))
        {
            return Err(err("FILTER_CHANGED", "查询或预览已变化，请重新核对"));
        }
        Ok(q)
    }
}

/// Collect complete bounded local ranking; never silently cut off a candidate set.
pub(crate) fn local_candidates(s: &Store, q: &Query) -> Result<Vec<Value>> {
    let mut q = q.clone();
    q.offset = 0;
    q.limit = 100;
    q.semantic_session.clear();
    let mut files = vec![];
    loop {
        let value = s.query(&q)?;
        if value["total"].as_u64().unwrap_or(0) > MAX_CANDIDATES as u64 {
            return Err(err(
                "SEARCH_LIMIT",
                "结果超过 10000 份，请缩小范围后使用稳定会话",
            ));
        }
        let page = value["files"].as_array().unwrap();
        files.extend(page.iter().cloned());
        if page.len() < 100 {
            break;
        }
        q.offset += 100;
    }
    Ok(files)
}

pub fn order(local: &[Value], hits: &[Hit], ranking: &str) -> Vec<String> {
    let local_ids: Vec<String> = local
        .iter()
        .map(|f| f["id"].as_str().unwrap().into())
        .collect();
    let strong: HashSet<String> = local
        .iter()
        .filter(|f| {
            f["searchMatch"]["sources"]
                .as_array()
                .is_some_and(|sources| {
                    sources
                        .iter()
                        .any(|source| source["kind"] == "filename" && source["exact"] == true)
                })
        })
        .map(|f| f["id"].as_str().unwrap().into())
        .collect();
    let mut ids = local_ids.clone();
    let mut seen: HashSet<String> = ids.iter().cloned().collect();
    for h in hits {
        if seen.insert(h.id.clone()) {
            ids.push(h.id.clone());
        }
    }
    if ranking == "rrf" {
        let mut scores: HashMap<String, f64> = HashMap::new();
        for (rank, id) in local_ids.iter().enumerate() {
            *scores.entry(id.clone()).or_default() += 1.0 / (60.0 + rank as f64 + 1.0);
        }
        for (rank, hit) in hits.iter().enumerate() {
            *scores.entry(hit.id.clone()).or_default() += 1.0 / (60.0 + rank as f64 + 1.0);
        }
        ids.sort_by(|a, b| {
            strong
                .contains(b)
                .cmp(&strong.contains(a))
                .then_with(|| scores[b].total_cmp(&scores[a]))
                .then(a.cmp(b))
        });
    }
    ids
}

struct Session {
    created: i64,
    fingerprint: String,
    data: String,
    model: String,
    config: Config,
    ids: Vec<String>,
    hits: Vec<Hit>,
    ranking: String,
    pending_vector: Option<Vec<f32>>,
    text: String,
}
#[derive(Default)]
pub struct Control {
    pub epoch: AtomicU64,
    sessions: Mutex<HashMap<String, Session>>,
}
impl Control {
    pub fn clear(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut sessions) = self.sessions.lock() {
            sessions.clear();
        }
    }
    pub fn remember(
        &self,
        s: &Store,
        q: &Query,
        c: &Config,
        hits: Vec<Hit>,
        ranking: &str,
    ) -> Result<String> {
        validate(s, q)?;
        let before = data_stamp(s)?;
        let local = if q.search_mode == "semantic" {
            vec![]
        } else {
            local_candidates(s, q)?
        };
        let ids = order(&local, &hits, ranking);
        if ids.len() > MAX_CANDIDATES {
            return Err(err("SEARCH_LIMIT", "候选超出会话上限，请缩小范围"));
        }
        if before != data_stamp(s)? {
            return Err(err("SEMANTIC_STALE", "索引或资料已变化，请重试"));
        }
        self.insert(Session {
            created: now(),
            fingerprint: fingerprint(q),
            data: before,
            model: c.stamp(),
            config: c.clone(),
            ids,
            hits,
            ranking: ranking.into(),
            pending_vector: None,
            text: q.text.trim().into(),
        })
    }
    /// Legacy semantic.search has no structural range. Its first query binds the
    /// scope and computes candidates locally from the already embedded vector.
    pub fn remember_pending(
        &self,
        s: &Store,
        c: &Config,
        text: &str,
        vector: Vec<f32>,
    ) -> Result<String> {
        self.insert(Session {
            created: now(),
            fingerprint: String::new(),
            data: data_stamp(s)?,
            model: c.stamp(),
            config: c.clone(),
            ids: vec![],
            hits: vec![],
            ranking: "legacy".into(),
            pending_vector: Some(vector),
            text: text.trim().into(),
        })
    }
    fn insert(&self, session: Session) -> Result<String> {
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| err("INTERNAL_ERROR", "搜索会话锁异常"))?;
        sessions.retain(|_, session| now() - session.created < TTL);
        if sessions.len() >= 8 {
            if let Some(old) = sessions
                .iter()
                .min_by_key(|(_, s)| s.created)
                .map(|(id, _)| id.clone())
            {
                sessions.remove(&old);
            }
        }
        let token = format!("search:{}", id());
        sessions.insert(token.clone(), session);
        Ok(token)
    }
    pub fn resolve(&self, s: &Store, q: &Query) -> Result<Value> {
        validate(s, q)?;
        let mut sessions = self
            .sessions
            .lock()
            .map_err(|_| err("INTERNAL_ERROR", "搜索会话锁异常"))?;
        let session = sessions
            .get_mut(&q.semantic_session)
            .filter(|session| {
                now() - session.created < TTL
                    && (session.fingerprint == fingerprint(q)
                        || (session.pending_vector.is_some() && session.text == q.text.trim()))
                    && data_stamp(s).is_ok_and(|stamp| stamp == session.data)
                    && s.semantic_config().is_ok_and(|c| {
                        c.enabled && c == session.config && c.stamp() == session.model
                    })
            })
            .ok_or_else(|| {
                err(
                    "SEMANTIC_EXPIRED",
                    "条件、资料或索引已变化，请重新发送智能补充",
                )
            })?;
        if let Some(vector) = session.pending_vector.as_ref() {
            let hits = s.semantic_rank_scoped(&session.config, vector, q)?;
            let local = if q.search_mode == "semantic" {
                vec![]
            } else {
                local_candidates(s, q)?
            };
            let ids = order(&local, &hits, "legacy");
            if ids.len() > MAX_CANDIDATES {
                return Err(err("SEARCH_LIMIT", "候选超出会话上限，请缩小范围"));
            }
            session.ids = ids;
            session.hits = hits;
            session.fingerprint = fingerprint(q);
            session.pending_vector = None;
        }
        if session
            .hits
            .iter()
            .any(|h| !s.semantic_file_current(&h.id).unwrap_or(false))
        {
            return Err(err("SEMANTIC_EXPIRED", "原件已变化，请重新发送智能补充"));
        }
        let ids: Vec<_> = session
            .ids
            .iter()
            .skip(q.offset)
            .take(q.limit.clamp(1, 100))
            .cloned()
            .collect();
        let mut page = q.clone();
        page.offset = 0;
        page.limit = 100;
        page.ranked_ids = Some(ids.clone());
        let mut result = s.semantic_result(&page, &session.hits)?;
        let files = result["files"].as_array_mut().unwrap();
        files.sort_by_key(|f| {
            ids.iter()
                .position(|id| Some(id.as_str()) == f["id"].as_str())
                .unwrap_or(usize::MAX)
        });
        let page_len = files.len();
        result["total"] = json!(session.ids.len());
        result["offset"] = json!(q.offset);
        result["hasMore"] = json!(q.offset.saturating_add(page_len) < session.ids.len());
        result["execution"] = json!({"fingerprint":session.fingerprint,"ranking":session.ranking,"session":q.semantic_session,"fixedCandidates":true,"modelRequests":0});
        if session.data != data_stamp(s)? {
            return Err(err("SEMANTIC_EXPIRED", "索引已变化，请重新发送智能补充"));
        }
        Ok(result)
    }
}

/// Scope hit lists again at commit time; callers cannot supply executable IDs.
pub fn scoped_hits(s: &Store, q: &Query, hits: Vec<Hit>) -> Result<Vec<Hit>> {
    let range = FilterSpec::compile(q)?;
    let mut st = s
        .conn
        .prepare(&format!("SELECT f.id FROM files f{}", range.sql))
        .map_err(sql_err)?;
    let ids: HashSet<String> = st
        .query_map(params_from_iter(range.args.iter()), |r| r.get(0))
        .map_err(sql_err)?
        .collect::<std::result::Result<_, _>>()
        .map_err(sql_err)?;
    Ok(hits.into_iter().filter(|h| ids.contains(&h.id)).collect())
}

#[cfg(test)]
#[path = "retrieval_tests.rs"]
mod tests;

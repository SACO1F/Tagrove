//! Local candidate matching and revision-bound evidence for saved questions.
use crate::{
    db::Store,
    fsops,
    model::{err, now, sql_err, FileRecord, Result},
    question_matches, questions,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
};

pub(crate) const SCHEMA_VERSION: i64 = 15;
const DDL: &[(&str, &str)] = &[
    ("question_findings", "CREATE TABLE question_findings(
        question_id TEXT NOT NULL REFERENCES questions(id) ON DELETE CASCADE,
        file_id TEXT NOT NULL,
        revision TEXT NOT NULL,
        identity TEXT NOT NULL,
        digest TEXT NOT NULL CHECK(length(digest)=64 AND digest NOT GLOB '*[^0-9a-f]*'),
        active INTEGER NOT NULL CHECK(active IN (0,1)),
        generation INTEGER NOT NULL CHECK(typeof(generation)='integer' AND generation>0),
        PRIMARY KEY(question_id,file_id,revision,identity,digest)
    )"),
    ("question_findings_active", "CREATE UNIQUE INDEX question_findings_active ON question_findings(question_id,file_id) WHERE active=1"),
    ("question_findings_digest", "CREATE INDEX question_findings_digest ON question_findings(question_id,digest,active)"),
    ("question_findings_reset", "CREATE TRIGGER question_findings_reset AFTER UPDATE OF text,project_id ON questions
        WHEN OLD.text IS NOT NEW.text OR OLD.project_id IS NOT NEW.project_id BEGIN
            DELETE FROM question_findings WHERE question_id=NEW.id;
        END"),
];

pub(crate) fn is_managed_trigger(name: &str, sql: &str) -> bool {
    let (expected_name, expected_sql) = DDL[3];
    name == expected_name && sql == expected_sql
}

pub(crate) fn migrate_with_backup(conn: &Connection, root: &std::path::Path) -> Result<()> {
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == question_matches::SCHEMA_VERSION {
        crate::db::protect_schema_migration(conn, root, "before-question-findings-schema-v14")?;
    }
    migrate(conn)
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    if version == question_matches::SCHEMA_VERSION {
        crate::db::validate_database(&tx)?;
        for (_, sql) in DDL {
            tx.execute_batch(sql).map_err(sql_err)?;
        }
        tx.execute(
            "INSERT INTO schema_migrations VALUES(?,?)",
            params![SCHEMA_VERSION, now()],
        )
        .map_err(sql_err)?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(sql_err)?;
    } else if version < SCHEMA_VERSION {
        return Err(err("VERSION_UNSUPPORTED", "长期问题匹配迁移需要 schema 14"));
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

pub(crate) fn validate(conn: &Connection) -> Result<()> {
    for (name, sql) in DDL {
        let actual: Option<String> = conn
            .query_row("SELECT sql FROM sqlite_master WHERE name=?", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(sql_err)?;
        if actual.as_deref() != Some(*sql) {
            return Err(err(
                "BACKUP_INVALID",
                format!("长期问题线索结构无效：{name}"),
            ));
        }
    }
    let invalid: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM question_findings f LEFT JOIN question_progress p ON p.question_id=f.question_id
                       WHERE p.question_id IS NULL OR f.generation>p.generation)",
        [], |r| r.get(0),
    ).map_err(sql_err)?;
    if invalid {
        return Err(err("BACKUP_INVALID", "长期问题线索序号无效"));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    id: String,
    expected_version: i64,
}

struct Candidate {
    id: String,
    generation: i64,
    source: Option<FileRecord>,
    matched: bool,
}

pub(crate) struct Batch {
    request: Request,
    project: Option<String>,
    candidates: Vec<Candidate>,
}

enum Outcome {
    Matched(FileRecord, String),
    NoMatch(Option<FileRecord>),
}

impl Outcome {
    fn source(&self) -> Option<&FileRecord> {
        match self {
            Self::Matched(source, _) => Some(source),
            Self::NoMatch(source) => source.as_ref(),
        }
    }
}

pub(crate) struct EvaluatedBatch {
    request: Request,
    project: Option<String>,
    results: Vec<(String, i64, Outcome)>,
    deferred: usize,
    scan_through: Option<i64>,
}

const BATCH_LIMIT: usize = 8;
// A later file or membership event must first be staged before this candidate is eligible.
const NO_NEWER_CHANGE: &str = "NOT EXISTS(SELECT 1 FROM question_changes c
    WHERE c.file_id=pc.file_id AND (c.project_id='' OR c.project_id=?2) AND c.generation>pc.generation)";

impl Store {
    pub(crate) fn question_match_plan(&self, value: &Value) -> Result<Option<Batch>> {
        self.question_match_plan_after(value, 0)
    }

    pub(crate) fn question_match_plan_after(
        &self,
        value: &Value,
        scan_after: i64,
    ) -> Result<Option<Batch>> {
        let request: Request =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let question = questions::get(&tx, &request.id)?;
        if question.version != request.expected_version {
            return Err(conflict());
        }
        if !question.active() {
            return Ok(None);
        }
        let mut plan = question.plan;
        let project = plan.constraints.project_id.take();
        let mut query = plan.to_legacy()?;
        // Definitions saved before matching could contain more than the FTS term limit.
        if query.text.split_whitespace().count() > 16 {
            query.search_mode = "metadata".into();
        }
        let indexed = query.search_mode == "unified" && self.search_enabled()?;
        let rows = {
            let sql = format!(
                "SELECT pc.file_id,pc.generation,f.id
                 FROM question_candidates pc
                 LEFT JOIN files f ON f.id=pc.file_id AND f.removed_at IS NULL AND f.status='available'
                    AND (?2 IS NULL OR EXISTS(SELECT 1 FROM project_files p WHERE p.project_id=?2 AND p.file_id=f.id))
                 WHERE pc.question_id=?1 AND pc.generation>?6 AND {NO_NEWER_CHANGE}
                    AND (f.id IS NULL OR NOT ?3 OR f.extension NOT IN ({})
                        OR EXISTS(SELECT 1 FROM search.docs d WHERE d.id=f.id AND d.revision=f.revision
                            AND d.identity=f.identity AND d.path=f.path AND d.parser=?4
                            AND d.state NOT IN ('queued','running')))
                 ORDER BY pc.generation,pc.file_id LIMIT ?5", crate::search::INDEXED_EXTENSIONS,
            );
            let mut statement = tx.prepare(&sql).map_err(sql_err)?;
            let rows = statement
                .query_map(
                    params![
                        request.id,
                        project,
                        indexed,
                        crate::search::PARSER,
                        BATCH_LIMIT,
                        scan_after,
                    ],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, Option<String>>(2)?,
                        ))
                    },
                )
                .map_err(sql_err)?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(sql_err)?
        };
        let ids: Vec<_> = rows.iter().filter_map(|(_, _, id)| id.clone()).collect();
        let mut hits = BTreeSet::new();
        if !ids.is_empty() {
            query.limit = BATCH_LIMIT;
            query.ranked_ids = Some(ids);
            let result = self.query(&query)?;
            for file in result["files"]
                .as_array()
                .ok_or_else(|| err("INTERNAL_ERROR", "本地匹配结果无效"))?
            {
                hits.insert(
                    file["id"]
                        .as_str()
                        .ok_or_else(|| err("INTERNAL_ERROR", "本地匹配缺少资料标识"))?
                        .to_owned(),
                );
            }
        }
        let mut candidates = Vec::new();
        for (id, generation, source) in rows {
            let source = source.map(|id| self.file_metadata(&id)).transpose()?;
            let matched = hits.contains(&id);
            candidates.push(Candidate {
                id,
                generation,
                source,
                matched,
            });
        }
        tx.commit().map_err(sql_err)?;
        Ok(Some(Batch {
            request,
            project,
            candidates,
        }))
    }

    pub(crate) fn question_match_commit(&mut self, batch: EvaluatedBatch) -> Result<Value> {
        self.question_match_commit_checked(batch, None)?
            .ok_or_else(conflict)
    }

    pub(crate) fn question_match_commit_checked(
        &mut self,
        batch: EvaluatedBatch,
        lease: Option<&str>,
    ) -> Result<Option<Value>> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        if let Some(lease) = lease {
            let valid: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM question_schedule WHERE question_id=? AND lease=?)",
                params![batch.request.id,lease], |r| r.get(0),
            ).map_err(sql_err)?;
            if !valid {
                return Ok(None);
            }
        }
        let question = questions::get(&tx, &batch.request.id)?;
        if question.version != batch.request.expected_version || !question.active() {
            return Err(conflict());
        }
        let id = &batch.request.id;
        let mut previous = BTreeMap::new();
        let mut processed = 0;
        let mut deferred = batch.deferred;
        for (file, generation, outcome) in batch.results {
            let eligible: bool = tx.query_row(&format!(
                "SELECT EXISTS(SELECT 1 FROM question_candidates pc WHERE pc.question_id=?1 AND pc.file_id=?3 AND pc.generation=?4 AND {NO_NEWER_CHANGE})"
            ), params![id,batch.project,file,generation], |r| r.get(0)).map_err(sql_err)?;
            if !eligible {
                deferred += 1;
                continue;
            }
            let source: Option<(String, String, String)> = tx.query_row(
                "SELECT f.revision,f.identity,f.path FROM files f WHERE f.id=?1 AND f.removed_at IS NULL AND f.status='available'
                    AND (?2 IS NULL OR EXISTS(SELECT 1 FROM project_files p WHERE p.project_id=?2 AND p.file_id=f.id))",
                params![file,batch.project], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
            ).optional().map_err(sql_err)?;
            if source
                .as_ref()
                .map(|(r, i, p)| (r.as_str(), i.as_str(), p.as_str()))
                != outcome
                    .source()
                    .map(|f| (f.revision.as_str(), f.identity.as_str(), f.path.as_str()))
            {
                deferred += 1;
                continue;
            }
            let current: Option<String> = tx.query_row(
                "SELECT digest FROM question_findings WHERE question_id=? AND file_id=? AND active=1",
                params![id,file], |r| r.get(0),
            ).optional().map_err(sql_err)?;
            for digest in current.iter().chain(match &outcome {
                Outcome::Matched(_, digest) => Some(digest),
                Outcome::NoMatch(_) => None,
            }) {
                if !previous.contains_key(digest) {
                    previous.insert(digest.clone(), digest_status(&tx, id, digest)?);
                }
            }
            tx.execute("UPDATE question_findings SET active=0,generation=? WHERE question_id=? AND file_id=? AND active=1",
                params![generation,id,file]).map_err(sql_err)?;
            if let Outcome::Matched(source, digest) = outcome {
                tx.execute(
                    "INSERT INTO question_findings VALUES(?,?,?,?,?,1,?)
                     ON CONFLICT(question_id,file_id,revision,identity,digest) DO UPDATE SET active=1,generation=excluded.generation",
                    params![id,file,source.revision,source.identity,digest,generation],
                ).map_err(sql_err)?;
            }
            tx.execute(
                "DELETE FROM question_candidates WHERE question_id=? AND file_id=?",
                params![id, file],
            )
            .map_err(sql_err)?;
            processed += 1;
        }
        let (mut new_count, mut invalidated_count) = (0, 0);
        for (digest, before) in previous {
            let after = digest_status(&tx, id, &digest)?;
            new_count += usize::from(before.is_none() && after == Some(true));
            invalidated_count += usize::from(before == Some(true) && after == Some(false));
        }
        let remaining: i64 = tx
            .query_row(
                "SELECT count(*) FROM question_candidates WHERE question_id=?",
                [id],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        let summary =
            crate::question_schedule::record_summary(&tx, id, new_count, invalidated_count)?;
        tx.commit().map_err(sql_err)?;
        Ok(Some(
            json!({"status":"active","processedCount":processed,"newCount":new_count,
            "invalidatedCount":invalidated_count,"deferredCount":deferred,"remainingCount":remaining,
            "summaryId":summary,"scanThrough":batch.scan_through}),
        ))
    }

    pub(crate) fn question_findings(&self, value: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Page {
            id: String,
            #[serde(default)]
            offset: u32,
        }
        let page: Page =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let question = questions::get(&tx, &page.id)?;
        let mut statement = tx.prepare(
            "WITH sources AS (
                SELECT digest,active,file_id,revision,
                       sum(active) OVER(PARTITION BY digest) AS active_count,
                       max(generation) OVER(PARTITION BY digest) AS latest,
                       row_number() OVER(PARTITION BY digest ORDER BY active DESC,generation DESC,file_id,revision) AS choice
                FROM question_findings WHERE question_id=?1
             )
             SELECT s.digest,s.active,s.active_count,s.latest,s.file_id,s.revision,f.name,
                    coalesce(d.decision,'unreviewed')
             FROM sources s LEFT JOIN files f ON f.id=s.file_id
             LEFT JOIN question_feedback d ON d.question_id=?1 AND d.digest=s.digest
             WHERE s.choice=1 ORDER BY s.latest DESC,s.digest LIMIT 50 OFFSET ?2",
        ).map_err(sql_err)?;
        let rows = statement.query_map(params![page.id,page.offset], |r| {
            let active: bool = r.get(1)?;
            Ok(json!({"digest":r.get::<_,String>(0)?,"status":if active {"current"} else {"invalidated"},
                "currentSourceCount":r.get::<_,i64>(2)?,"generation":r.get::<_,i64>(3)?,"feedback":r.get::<_,String>(7)?,
                "source":{"fileId":r.get::<_,String>(4)?,"revision":r.get::<_,String>(5)?,
                    "name":r.get::<_,Option<String>>(6)?}}))
        }).map_err(sql_err)?;
        let findings = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql_err)?;
        Ok(json!({"version":question.version,"findings":findings}))
    }

    pub(crate) fn question_finding_source(&self, value: &Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct SourceRequest {
            id: String,
            digest: String,
            file_id: String,
            revision: String,
        }
        let request: SourceRequest =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let current: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM question_findings s
             JOIN questions q ON q.id=s.question_id
             JOIN files f ON f.id=s.file_id AND f.revision=s.revision AND f.identity=s.identity
             WHERE s.question_id=?1 AND s.digest=?2 AND s.file_id=?3 AND s.revision=?4 AND s.active=1
               AND f.removed_at IS NULL AND f.status='available'
               AND (q.project_id IS NULL OR EXISTS(SELECT 1 FROM project_files p WHERE p.project_id=q.project_id AND p.file_id=f.id)))",
            params![request.id,request.digest,request.file_id,request.revision], |r| r.get(0),
        ).map_err(sql_err)?;
        let stale = || err("QUESTION_SOURCE_STALE", "线索来源已变化，请刷新后核对");
        if !current {
            return Err(stale());
        }
        let source = self.file_metadata(&request.file_id)?;
        open_current(&source).map_err(|_| stale())?;
        Ok(json!({"fileId":source.id}))
    }
}

fn digest_status(conn: &Connection, id: &str, digest: &str) -> Result<Option<bool>> {
    conn.query_row(
        "SELECT max(active) FROM question_findings WHERE question_id=? AND digest=?",
        params![id, digest],
        |r| r.get(0),
    )
    .map_err(sql_err)
}

fn conflict() -> String {
    err("VERSION_CONFLICT", "长期问题已变化，请刷新后重试")
}

impl Batch {
    pub(crate) fn evaluate(self) -> EvaluatedBatch {
        let scan_through = self.candidates.last().map(|candidate| candidate.generation);
        let mut results = Vec::new();
        let mut deferred = 0;
        for candidate in self.candidates {
            let outcome = match candidate.source {
                Some(source) => match inspect_source(&source, candidate.matched) {
                    Ok(Some(digest)) => Outcome::Matched(source, digest),
                    Ok(None) => Outcome::NoMatch(Some(source)),
                    Err(_) => {
                        deferred += 1;
                        continue;
                    }
                },
                None => Outcome::NoMatch(None),
            };
            results.push((candidate.id, candidate.generation, outcome));
        }
        EvaluatedBatch {
            request: self.request,
            project: self.project,
            results,
            deferred,
            scan_through,
        }
    }
}

fn open_current(source: &FileRecord) -> std::io::Result<File> {
    let file = File::open(&source.path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || fsops::identity(&file) != source.identity
        || fsops::revision(&metadata) != source.revision
    {
        return Err(std::io::Error::other("source changed"));
    }
    Ok(file)
}

fn inspect_source(source: &FileRecord, matched: bool) -> std::io::Result<Option<String>> {
    let file = open_current(source)?;
    if !matched {
        return Ok(None);
    }
    let expected = file.metadata()?.len();
    let mut remaining = file.take(expected.saturating_add(1));
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let length = remaining.read(&mut buffer)?;
        if length == 0 {
            break;
        }
        digest.update(&buffer[..length]);
    }
    if remaining.limit() != 1 {
        return Err(std::io::Error::other("source changed"));
    }
    open_current(source)?;
    Ok(Some(format!("{:x}", digest.finalize())))
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    crate::question_schedule::drop_schema(conn);
    for (name, sql) in DDL.iter().rev() {
        let kind = sql.split_ascii_whitespace().nth(1).unwrap();
        let kind = if kind == "UNIQUE" { "INDEX" } else { kind };
        conn.execute_batch(&format!("DROP {kind} {name}")).unwrap();
    }
    conn.execute(
        "DELETE FROM schema_migrations WHERE version=?",
        [SCHEMA_VERSION],
    )
    .unwrap();
}

#[cfg(test)]
#[path = "question_findings_tests.rs"]
mod tests;

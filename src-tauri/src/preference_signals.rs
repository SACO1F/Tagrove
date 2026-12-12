//! F02 snapshot adapter. Call resolution on a dedicated Store outside the AppState lock.
use crate::{
    db::Store,
    model::{err, sql_err, Result},
    preference_rank as rank,
    preferences::Target,
    visual_region_cache::PreferenceCrop,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
fn hash(v: &Value) -> String {
    format!("{:x}", Sha256::digest(v.to_string().as_bytes()))
}
/// Dedicated reader for preference work. Opening it never runs Store migrations.
pub(crate) fn open_reader(root: &std::path::Path, library_id: &str) -> Result<Store> {
    let database = root.join("library.sqlite");
    for path in [
        root.to_path_buf(),
        database.clone(),
        database.with_extension("sqlite-wal"),
        database.with_extension("sqlite-shm"),
        database.with_extension("sqlite-journal"),
    ] {
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if crate::fsops::is_link(&metadata) => {
                return Err(err("PREFERENCE_STALE", "偏好资料库路径不可为链接"))
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(err("PREFERENCE_STALE", error)),
        }
    }
    let conn = Connection::open_with_flags(database, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(sql_err)?;
    conn.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(sql_err)?;
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(sql_err)?;
    if version != crate::db::CURRENT_SCHEMA_VERSION {
        return Err(err("PREFERENCE_STALE", "偏好读取需要当前资料库版本"));
    }
    let actual: String = conn
        .query_row("SELECT value FROM library_meta WHERE key='id'", [], |row| {
            row.get(0)
        })
        .map_err(sql_err)?;
    if actual != library_id {
        return Err(err("PREFERENCE_STALE", "资料库身份已变化"));
    }
    Ok(Store {
        conn,
        root: root.to_path_buf(),
        viewing: Default::default(),
        undo: vec![],
        recovery_notice: String::new(),
        embedding_cache: Default::default(),
    })
}
pub(crate) fn open_cache(root: &std::path::Path, kind: &str) -> Result<Option<Connection>> {
    if !["visual", "visual-regions"].contains(&kind) {
        return Err(err("INVALID_INPUT", "未知缓存"));
    }
    let directory = root.join("cache").join(kind);
    let path = directory.join("vectors.sqlite");
    for p in [
        root.to_path_buf(),
        root.join("cache"),
        directory,
        path.clone(),
        path.with_extension("sqlite-wal"),
        path.with_extension("sqlite-shm"),
        path.with_extension("sqlite-journal"),
    ] {
        match std::fs::symlink_metadata(&p) {
            Ok(m) if crate::fsops::is_link(&m) => {
                return Err(err("VISUAL_STORAGE", "缓存不可为链接"))
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(err("VISUAL_STORAGE", e)),
        }
    }
    if !path.exists() {
        return Ok(None);
    }
    let c = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(sql_err)?;
    c.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(sql_err)?;
    Ok(Some(c))
}
#[derive(Clone)]
struct Row {
    target: Value,
    decision: String,
    version: i64,
    raw: String,
}
pub(crate) struct Plan {
    pub context: rank::Context,
    root: std::path::PathBuf,
    token: String,
    rows: Vec<Row>,
    possible_positive_sources: usize,
    pub omitted: i64,
}
impl Plan {
    pub(crate) fn possible_positive_sources(&self) -> usize {
        self.possible_positive_sources
    }
}
pub(crate) struct Snapshot {
    pub context: rank::Context,
    pub signals: Vec<rank::Signal>,
    pub fingerprint: String,
    pub omitted: i64,
    pub skipped: Vec<String>,
    root: std::path::PathBuf,
}

pub(crate) enum RankingSignals {
    /// The collected plan cannot meet the source floor even if every liked target is usable.
    InsufficientSources(Plan),
    Resolved(Snapshot),
}

impl RankingSignals {
    pub(crate) fn validate_while(&self, s: &Store, is_active: &dyn Fn() -> bool) -> Result<()> {
        match self {
            Self::InsufficientSources(plan) => {
                check_active(is_active)?;
                current(s, plan)?;
                check_active(is_active)
            }
            Self::Resolved(snapshot) => validate_while(s, snapshot, is_active),
        }
    }
}
fn dimension(d: &rank::Dimension) -> &'static str {
    match d {
        rank::Dimension::Overall => "overall",
        rank::Dimension::Space => "space",
        rank::Dimension::Shelter => "shelter",
        rank::Dimension::Materials => "materials",
        rank::Dimension::Conditions => "conditions",
    }
}
pub(crate) fn collect(
    s: &Store,
    scope: rank::Scope,
    scene: &str,
    d: rank::Dimension,
) -> Result<Plan> {
    let scene = scene.trim();
    if !(1..=64).contains(&scene.chars().count()) {
        return Err(err("INVALID_INPUT", "场景无效"));
    }
    let tx = s.conn.unchecked_transaction().map_err(sql_err)?;
    let (key, project) = match &scope {
        rank::Scope::Library => ("library".to_string(), Value::Null),
        rank::Scope::Project(id) => {
            let value: Option<(String, i64)> = tx
                .query_row("SELECT state,version FROM projects WHERE id=?", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()
                .map_err(sql_err)?;
            let Some((state, version)) = value else {
                return Err(err("PREFERENCE_STALE", "项目已不存在"));
            };
            if state != "active" {
                return Err(err("PREFERENCE_STALE", "归档项目不能用于偏好排序"));
            }
            (format!("project:{id}"), json!([id, state, version]))
        }
    };
    let sv: i64 = tx
        .query_row(
            "SELECT version FROM preference_scopes WHERE id=?",
            [&key],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .unwrap_or(1);
    let count:i64=tx.query_row("SELECT count(*) FROM preference_feedback WHERE scope_id=? AND scene=? AND dimension=? AND decision IS NOT NULL",params![key,scene,dimension(&d)],|r|r.get(0)).map_err(sql_err)?;
    let mut stmt=tx.prepare("SELECT target_json,decision,version,updated_at FROM preference_feedback WHERE scope_id=? AND scene=? AND dimension=? AND decision IS NOT NULL ORDER BY updated_at DESC,target_json LIMIT 50").map_err(sql_err)?;
    let data = stmt
        .query_map(params![key, scene, dimension(&d)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .map_err(sql_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(sql_err)?;
    drop(stmt);
    let mut rows = Vec::new();
    let mut proof = Vec::new();
    let mut positive_sources = BTreeSet::new();
    for (raw, decision, version, updated) in data {
        let target: Target = serde_json::from_str(&raw).map_err(|e| err("BACKUP_INVALID", e))?;
        let fid = match &target {
            Target::File { file_id, .. } => file_id.as_str(),
            Target::ImageReference { body, .. } => body.source().0,
        };
        if decision == "liked" {
            positive_sources.insert(fid.to_owned());
        }
        let file: Option<Value> = tx
            .query_row(
                "SELECT revision,identity,path,status,removed_at FROM files WHERE id=?",
                [fid],
                |r| {
                    Ok(json!([
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<i64>>(4)?
                    ]))
                },
            )
            .optional()
            .map_err(sql_err)?;
        let member = if let rank::Scope::Project(pid) = &scope {
            tx.query_row(
                "SELECT version FROM project_files WHERE project_id=? AND file_id=?",
                params![pid, fid],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(sql_err)?
        } else {
            None
        };
        let reference = if let Target::ImageReference { reference_id, .. } = &target {
            crate::evidence_refs::snapshot(&tx, reference_id).ok()
        } else {
            None
        };
        proof.push(json!([
            raw, decision, version, updated, file, member, reference
        ]));
        rows.push(Row {
            target: serde_json::to_value(target).unwrap(),
            decision,
            version,
            raw,
        });
    }
    let epoch: i64 = tx
        .pragma_query_value(None, "data_version", |r| r.get(0))
        .map_err(sql_err)?;
    let library_id: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key='portableLibraryId'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    let token = hash(&json!([
        key,
        scene,
        dimension(&d),
        sv,
        project,
        count,
        proof,
        library_id,
        epoch,
        s.conn.total_changes()
    ]));
    tx.commit().map_err(sql_err)?;
    Ok(Plan {
        context: rank::Context {
            scope,
            scene: scene.into(),
            dimension: d,
            scope_version: sv as u64,
        },
        root: s.root.clone(),
        token,
        rows,
        possible_positive_sources: positive_sources.len(),
        omitted: (count - 50).max(0),
    })
}
fn current(s: &Store, p: &Plan) -> Result<()> {
    if s.root != p.root
        || collect(
            s,
            p.context.scope.clone(),
            &p.context.scene,
            p.context.dimension.clone(),
        )?
        .token
            != p.token
    {
        return Err(err("PREFERENCE_STALE", "偏好快照已变化"));
    }
    Ok(())
}
fn resolve_target(
    s: &Store,
    context: &rank::Context,
    row: &Row,
    previous_crop: &mut Option<PreferenceCrop>,
) -> Result<(String, String, Option<Value>)> {
    let target: Target =
        serde_json::from_value(row.target.clone()).map_err(|e| err("BACKUP_INVALID", e))?;
    let (fid, revision, identity) = match &target {
        Target::File {
            file_id,
            revision,
            identity,
        } => (file_id.as_str(), revision.as_str(), identity.as_str()),
        Target::ImageReference { body, .. } => body.source(),
    };
    let (fid, revision, identity) = (fid.to_string(), revision.to_string(), identity.to_string());
    let f = s.file_metadata(&fid)?;
    if f.revision != revision || f.identity != identity || f.status != "available" {
        return Err(err("PREFERENCE_STALE", "来源修订变化"));
    }
    if let rank::Scope::Project(pid) = &context.scope {
        let member: bool = s
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM project_files WHERE project_id=? AND file_id=?)",
                params![pid, fid],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if !member {
            return Err(err("PREFERENCE_STALE", "来源不在项目中"));
        }
    }
    match target {
        Target::File { file_id, .. } => {
            let (digest, v) = crate::visual_index::preference_vector(s, &file_id)?;
            Ok((file_id, digest, v))
        }
        Target::ImageReference {
            reference_id,
            reference_version,
            body,
        } => {
            let r = crate::evidence_refs::snapshot(&s.conn, &reference_id)?;
            if r["state"] != "active"
                || r["version"] != reference_version
                || r["body"] != serde_json::to_value(&body).unwrap()
                || r["fileId"] != fid
                || matches!(&context.scope,rank::Scope::Project(pid) if r["projectId"]!=*pid)
            {
                return Err(err("PREFERENCE_STALE", "引用已变化"));
            }
            let crate::evidence_refs::Body::Image { source, rect } = body else {
                return Err(err("INVALID_INPUT", "仅支持图片区域"));
            };
            // Both passes use the same plan row. After rechecking the reference,
            // the cache read verifies the original bytes against the first crop.
            let crop = match previous_crop.take() {
                Some(crop) => crop,
                None => {
                    let prepared = crate::visual_region::prepare(s, &source, &rect)?;
                    PreferenceCrop::from_prepared(&prepared)
                }
            };
            let value = crop.read(s)?;
            let digest = crop.source_digest().to_owned();
            *previous_crop = Some(crop);
            Ok((source.file_id, digest, value))
        }
    }
}
pub(crate) fn resolve(s: &Store, plan: Plan) -> Result<Snapshot> {
    resolve_while(s, plan, &|| true)
}

/// Use after selecting a ranking mode that requires the positive source floor.
pub(crate) fn resolve_for_ranking_while(
    s: &Store,
    plan: Plan,
    is_active: &dyn Fn() -> bool,
) -> Result<RankingSignals> {
    if plan.possible_positive_sources() < rank::MIN_POSITIVE_SOURCES {
        check_active(is_active)?;
        current(s, &plan)?;
        check_active(is_active)?;
        return Ok(RankingSignals::InsufficientSources(plan));
    }
    resolve_while(s, plan, is_active).map(RankingSignals::Resolved)
}

pub(crate) fn resolve_while(
    s: &Store,
    plan: Plan,
    is_active: &dyn Fn() -> bool,
) -> Result<Snapshot> {
    resolve_with(s, plan, is_active, || {})
}

fn check_active(is_active: &dyn Fn() -> bool) -> Result<()> {
    if !is_active() {
        return Err(err("PREFERENCE_CANCELLED", "偏好解析已取消"));
    }
    Ok(())
}

fn resolve_with(
    s: &Store,
    plan: Plan,
    is_active: &dyn Fn() -> bool,
    between_passes: impl FnOnce(),
) -> Result<Snapshot> {
    check_active(is_active)?;
    current(s, &plan)?;
    let mut signals = Vec::new();
    let mut proof = Vec::new();
    let mut skipped = Vec::new();
    let mut crops: Vec<_> = plan.rows.iter().map(|_| None).collect();
    for (row, crop) in plan.rows.iter().zip(&mut crops) {
        check_active(is_active)?;
        match resolve_target(s, &plan.context, row, crop) {
            Ok((fid, stamp, value)) => {
                proof.push(json!([row.raw, stamp, value]));
                let vector = value.map(|v| rank::Vector {
                    space: v["spaceId"].as_str().unwrap().into(),
                    values: v["vector"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| x.as_f64().unwrap())
                        .collect(),
                });
                if vector.is_none() {
                    skipped.push("vector-missing".into());
                }
                signals.push(rank::Signal {
                    context: plan.context.clone(),
                    target_id: hash(&row.target),
                    source_id: fid,
                    source_stamp: stamp,
                    version: row.version as u64,
                    current: true,
                    decision: if row.decision == "liked" {
                        rank::Decision::Liked
                    } else {
                        rank::Decision::Unsuitable
                    },
                    vector,
                });
            }
            Err(e) => {
                proof.push(json!([row.raw, e]));
                skipped.push(e);
            }
        }
    }
    between_passes();
    check_active(is_active)?;
    let mut verified = Vec::new();
    for (row, crop) in plan.rows.iter().zip(&mut crops) {
        check_active(is_active)?;
        match resolve_target(s, &plan.context, row, crop) {
            Ok((_, stamp, value)) => verified.push(json!([row.raw, stamp, value])),
            Err(e) => verified.push(json!([row.raw, e])),
        }
    }
    check_active(is_active)?;
    if hash(&json!(proof)) != hash(&json!(verified)) {
        return Err(err("PREFERENCE_STALE", "核验期间来源或缓存变化"));
    }
    current(s, &plan)?;
    let fingerprint = hash(&json!([
        plan.token,
        proof,
        crate::visual_host::SPACE,
        rank::ALGORITHM
    ]));
    check_active(is_active)?;
    Ok(Snapshot {
        context: plan.context,
        signals,
        fingerprint,
        omitted: plan.omitted,
        skipped,
        root: plan.root,
    })
}
pub(crate) fn validate(s: &Store, snapshot: &Snapshot) -> Result<()> {
    validate_while(s, snapshot, &|| true)
}

pub(crate) fn validate_while(
    s: &Store,
    snapshot: &Snapshot,
    is_active: &dyn Fn() -> bool,
) -> Result<()> {
    check_active(is_active)?;
    if s.root != snapshot.root {
        return Err(err("PREFERENCE_STALE", "资料库已切换"));
    }
    let latest = resolve_while(
        s,
        collect(
            s,
            snapshot.context.scope.clone(),
            &snapshot.context.scene,
            snapshot.context.dimension.clone(),
        )?,
        is_active,
    )?;
    if latest.fingerprint != snapshot.fingerprint {
        return Err(err("PREFERENCE_STALE", "来源或向量缓存已变化"));
    }
    check_active(is_active)
}
#[cfg(test)]
#[path = "preference_resource_tests.rs"]
mod resource_tests;
#[cfg(test)]
#[path = "preference_signals_tests.rs"]
mod tests;

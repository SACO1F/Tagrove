//! SQLite storage for branch heads and immutable creation snapshots.
use super::{
    Baseline, Branch, Judgment, Material, Origin, Records, Reference, Revision, State, Status,
};
use crate::{
    boards::{self, Content},
    db::{self, Store},
    decisions::{Decision, Link},
    evidence_refs::{self, Body},
    model::{err, id, now, sql_err, Result},
    projects,
};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

pub(crate) const SCHEMA_VERSION: i64 = 20;
const BASELINE_TRIGGER: (&str, &str) = ("branch_baseline_immutable", "CREATE TRIGGER branch_baseline_immutable BEFORE UPDATE ON branch_baselines BEGIN SELECT RAISE(ABORT,'immutable branch baseline'); END");
const DDL: &[(&str, &str)] = &[
    ("branch_baselines", "CREATE TABLE branch_baselines(id TEXT PRIMARY KEY NOT NULL,project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,board_id TEXT NOT NULL REFERENCES boards(id) DEFERRABLE INITIALLY DEFERRED,parent_id TEXT REFERENCES branches(id) DEFERRABLE INITIALLY DEFERRED,parent_version INTEGER CHECK(parent_version IS NULL OR (typeof(parent_version)='integer' AND parent_version BETWEEN 1 AND 9007199254740991)),state_json TEXT NOT NULL CHECK(typeof(state_json)='text' AND json_valid(state_json) AND length(CAST(state_json AS BLOB))<=2097152),CHECK((parent_id IS NULL)=(parent_version IS NULL)),UNIQUE(parent_id,parent_version))"),
    ("branches", "CREATE TABLE branches(id TEXT PRIMARY KEY NOT NULL,project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,board_id TEXT NOT NULL REFERENCES boards(id) DEFERRABLE INITIALLY DEFERRED,baseline_id TEXT NOT NULL REFERENCES branch_baselines(id) DEFERRABLE INITIALLY DEFERRED,name TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('active','archived')),version INTEGER NOT NULL CHECK(typeof(version)='integer' AND version BETWEEN 1 AND 9007199254740991),state_json TEXT NOT NULL CHECK(typeof(state_json)='text' AND json_valid(state_json) AND length(CAST(state_json AS BLOB))<=2097152))"),
    ("branches_project", "CREATE INDEX branches_project ON branches(project_id,board_id,id)"),
    ("branches_baseline", "CREATE INDEX branches_baseline ON branches(baseline_id)"),
    ("branch_baselines_project", "CREATE INDEX branch_baselines_project ON branch_baselines(project_id,board_id,id)"),
    BASELINE_TRIGGER,
];

pub(crate) fn is_managed_trigger(name: &str, sql: &str) -> bool {
    (name, sql) == BASELINE_TRIGGER
}

pub(crate) fn migrate_with_backup(conn: &Connection, root: &Path) -> Result<()> {
    migrate_inner(conn, Some(root))
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    migrate_inner(conn, None)
}

fn migrate_inner(conn: &Connection, root: Option<&Path>) -> Result<()> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate).map_err(sql_err)?;
    let version: i64 = tx
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql_err)?;
    match version {
        SCHEMA_VERSION.. => {}
        crate::preferences::SCHEMA_VERSION => {
            db::validate_database(&tx)?;
            if let Some(root) = root {
                db::protect_schema_migration_locked(&tx, root, "before-branches-schema-v19")?;
            }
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
        }
        _ => return Err(err("VERSION_UNSUPPORTED", "方案分支迁移需要 schema 19")),
    }
    validate(&tx)?;
    tx.commit().map_err(sql_err)
}

fn invalid(message: impl std::fmt::Display) -> String {
    err("BACKUP_INVALID", message)
}

pub(crate) fn validate_legacy(conn: &Connection) -> Result<()> {
    let mut stmt = conn
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name=?)")
        .map_err(sql_err)?;
    for (name, _) in DDL {
        if stmt
            .query_row([name], |r| r.get::<_, bool>(0))
            .map_err(sql_err)?
        {
            return Err(invalid("方案分支结构与声明版本不一致"));
        }
    }
    Ok(())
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
            return Err(invalid(format!("方案分支结构无效 {name}")));
        }
    }
    let registered: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?)",
            [SCHEMA_VERSION],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    let orphaned: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM branch_baselines b WHERE NOT EXISTS(SELECT 1 FROM branches WHERE baseline_id=b.id))", [], |r| r.get(0)).map_err(sql_err)?;
    if !registered || orphaned {
        return Err(invalid("方案分支迁移记录或基准归属无效"));
    }
    let mut stmt = conn.prepare("SELECT id FROM branches").map_err(sql_err)?;
    for row in stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
    {
        load(conn, &row.map_err(sql_err)?).map_err(invalid)?;
    }
    Ok(())
}

pub(super) fn encode(state: &State) -> Result<String> {
    serde_json::to_string(state).map_err(|e| err("BRANCH_INVALID", e))
}

pub(super) fn decode(
    conn: &Connection,
    raw: Option<String>,
    project: &str,
    board: &str,
) -> Result<Arc<State>> {
    let raw = raw
        .filter(|s| s.len() <= super::MAX_SNAPSHOT_BYTES)
        .ok_or_else(|| invalid("方案快照超限"))?;
    let state: State = serde_json::from_str(&raw).map_err(invalid)?;
    state.validate().map_err(invalid)?;
    if state.board.project_id != project || state.board.id != board {
        return Err(invalid("方案快照的项目或研究板不一致"));
    }
    // Serde maps can collapse repeated IDs. Persisted snapshots have one canonical encoding.
    if encode(&state).map_err(invalid)? != raw {
        return Err(invalid("方案快照不是规范形式"));
    }
    let mut ref_project = conn
        .prepare_cached("SELECT project_id FROM evidence_refs WHERE id=?")
        .map_err(sql_err)?;
    for id in state.records.references.keys() {
        let owner: Option<String> = ref_project
            .query_row([id], |r| r.get(0))
            .optional()
            .map_err(sql_err)?;
        if owner.is_some_and(|owner| owner != project) {
            return Err(invalid("方案引用属于其他项目"));
        }
    }
    Ok(Arc::new(state))
}

pub(super) fn state_name(status: Status) -> &'static str {
    match status {
        Status::Active => "active",
        Status::Archived => "archived",
    }
}

pub(super) fn root_identity(raw: &str) -> String {
    format!("board:{:x}", Sha256::digest(raw))
}

pub(super) fn fork_identity(parent: &str, version: u64) -> String {
    format!("fork:{parent}:{version}")
}

struct Header {
    id: String,
    project: String,
    board: String,
    baseline_id: String,
    version: u64,
}

fn header(r: &Row<'_>) -> rusqlite::Result<Header> {
    Ok(Header {
        id: r.get(0)?,
        project: r.get(1)?,
        board: r.get(2)?,
        baseline_id: r.get(3)?,
        version: r.get(4)?,
    })
}

fn load_baseline(
    conn: &Connection,
    branch: &Header,
    lineage: &mut BTreeSet<String>,
) -> Result<Arc<Baseline>> {
    boards::id(&branch.id).map_err(invalid)?;
    boards::version(branch.version).map_err(invalid)?;
    if lineage.len() >= super::MAX_BRANCH_DEPTH || !lineage.insert(branch.id.clone()) {
        return Err(invalid("方案分支层级无效或循环"));
    }
    let (project, board, parent, version, raw): (String, String, Option<String>, Option<u64>, Option<String>) = conn.query_row(
        "SELECT project_id,board_id,parent_id,parent_version,CASE WHEN length(CAST(state_json AS BLOB))<=2097152 THEN state_json END FROM branch_baselines WHERE id=?",
        [&branch.baseline_id], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?)),
    ).optional().map_err(sql_err)?.ok_or_else(|| invalid("方案缺少创建基准"))?;
    if project != branch.project || board != branch.board {
        return Err(invalid("方案基准与项目或研究板不匹配"));
    }
    let origin = match (parent, version) {
        (None, None)
            if raw
                .as_deref()
                .is_some_and(|raw| root_identity(raw) == branch.baseline_id) =>
        {
            Origin::Board {
                id: branch.baseline_id.clone(),
                state: decode(conn, raw, &project, &board)?,
            }
        }
        (Some(parent), Some(version)) if fork_identity(&parent, version) == branch.baseline_id => {
            boards::version(version).map_err(invalid)?;
            let ancestor = conn
                .query_row(
                    "SELECT id,project_id,board_id,baseline_id,version FROM branches WHERE id=?",
                    [&parent],
                    header,
                )
                .optional()
                .map_err(sql_err)?
                .ok_or_else(|| invalid("父分支不存在"))?;
            if ancestor.version < version || ancestor.project != project || ancestor.board != board
            {
                return Err(invalid("父分支版本或归属无效"));
            }
            let baseline = load_baseline(conn, &ancestor, lineage)?;
            let state = decode(conn, raw, &project, &board)?;
            if state.board.version < baseline.state().board.version {
                return Err(invalid("父分支的研究板版本倒退"));
            }
            if ancestor.version == version {
                // The current parent and the captured parent describe the same revision.
                let current: Option<String> = conn.query_row("SELECT CASE WHEN length(CAST(state_json AS BLOB))<=2097152 THEN state_json END FROM branches WHERE id=?", [&parent], |r| r.get(0)).map_err(sql_err)?;
                if *decode(conn, current, &project, &board)? != *state {
                    return Err(invalid("同一父分支版本对应不同快照"));
                }
            }
            Origin::Fork {
                parent: Revision {
                    id: parent,
                    version,
                    baseline,
                    state,
                },
            }
        }
        _ => return Err(invalid("方案基准标识无效")),
    };
    Ok(Arc::new(Baseline(origin)))
}

pub(super) fn load(conn: &Connection, id: &str) -> Result<Branch> {
    let (row, name, status, raw): (Header, String, String, Option<String>) = conn.query_row(
        "SELECT id,project_id,board_id,baseline_id,version,name,state,CASE WHEN length(CAST(state_json AS BLOB))<=2097152 THEN state_json END FROM branches WHERE id=?",
        [id], |r| Ok((header(r)?, r.get(5)?, r.get(6)?, r.get(7)?)),
    ).optional().map_err(sql_err)?.ok_or_else(|| err("BRANCH_NOT_FOUND", "方案分支不存在"))?;
    let owner: Option<String> = conn
        .query_row(
            "SELECT project_id FROM boards WHERE id=?",
            [&row.board],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    if owner.as_deref() != Some(&row.project) {
        return Err(invalid("方案研究板归属无效"));
    }
    boards::title(&name).map_err(invalid)?;
    let status = match status.as_str() {
        "active" => Status::Active,
        "archived" => Status::Archived,
        _ => return Err(invalid("方案状态无效")),
    };
    let baseline = load_baseline(conn, &row, &mut BTreeSet::new())?;
    let state = decode(conn, raw, &row.project, &row.board)?;
    if state.board.version < baseline.state().board.version
        || (row.version == 1 && *state != *baseline.state())
    {
        return Err(invalid("方案当前状态与创建基准不一致"));
    }
    Ok(Branch {
        name,
        status,
        head: Revision {
            id: row.id,
            version: row.version,
            baseline,
            state,
        },
    })
}

pub(crate) enum CreateFrom<'a> {
    Board {
        project_id: &'a str,
        expected_project_version: i64,
        board_id: &'a str,
        expected_board_version: u64,
        materials: &'a BTreeSet<String>,
    },
    Fork {
        parent_id: &'a str,
        expected_version: u64,
    },
}

#[derive(Default)]
pub(crate) struct Edit<'a> {
    pub board_changes: Option<&'a [u8]>,
    pub materials: Option<BTreeMap<String, Material>>,
    pub references: Option<&'a BTreeSet<String>>,
    pub decision: Option<DecisionChange>,
}

#[derive(serde::Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum DecisionChange {
    Create {
        explanation: String,
        reason: String,
        links: BTreeSet<Link>,
    },
    Update {
        id: String,
        expected_version: u64,
        explanation: String,
        reason: String,
        links: BTreeSet<Link>,
    },
    Remove {
        id: String,
        expected_version: u64,
    },
}

pub(super) fn require_active(project: &serde_json::Value) -> Result<()> {
    if project["state"] != "active" {
        return Err(err("PROJECT_ARCHIVED", "请恢复项目后再写入方案分支"));
    }
    Ok(())
}

fn project_material(conn: &Connection, project: &str, id: &str) -> Result<Material> {
    conn.query_row(
        "SELECT m.intent,m.state FROM project_files m JOIN files f ON f.id=m.file_id WHERE m.project_id=? AND m.file_id=? AND f.removed_at IS NULL",
        params![project, id], |r| {
            let state: String = r.get(1)?;
            let judgment = if state == "adopted" { Judgment::Adopted } else { Judgment::Reference };
            Ok(Material { intent: r.get(0)?, judgment })
        },
    ).optional().map_err(sql_err)?.ok_or_else(|| err("BRANCH_SCOPE", format!("资料不在当前项目 {id}")))
}

fn capture_reference(
    conn: &Connection,
    project: &str,
    id: &str,
    existing_board_ref: bool,
) -> Result<Reference> {
    let saved = evidence_refs::snapshot(conn, id)?;
    if saved["projectId"] != project || (!existing_board_ref && saved["state"] != "active") {
        return Err(err(
            "BRANCH_SCOPE",
            format!("引用不在当前项目或已删除 {id}"),
        ));
    }
    let version = saved["version"]
        .as_u64()
        .ok_or_else(|| invalid("引用版本无效"))?;
    let note = saved["note"]
        .as_str()
        .ok_or_else(|| invalid("引用备注无效"))?;
    let body: Body = serde_json::from_value(saved["body"].clone()).map_err(invalid)?;
    body.check()?;
    let fallback = match &body {
        Body::Text { anchor } => &anchor.quote,
        Body::Image { .. } => "图片区域",
    };
    let summary = if note.trim().is_empty() {
        fallback
    } else {
        note
    };
    let mut end = summary.len().min(4096);
    while !summary.is_char_boundary(end) {
        end -= 1;
    }
    Ok(Reference {
        version,
        summary: summary[..end].replace('\0', ""),
    })
}

fn change_decision(
    decisions: &mut BTreeMap<String, Decision>,
    change: DecisionChange,
) -> Result<()> {
    let previous = |id: &str, version: u64| {
        decisions
            .get(id)
            .filter(|d| d.version == version)
            .ok_or_else(|| err("BRANCH_CONFLICT", "取舍版本已变化，请重新读取"))
    };
    match change {
        DecisionChange::Create {
            explanation,
            reason,
            links,
        } => {
            let key = id();
            decisions.insert(
                key,
                Decision {
                    version: 1,
                    explanation,
                    reason,
                    links,
                },
            );
        }
        DecisionChange::Update {
            id,
            expected_version,
            explanation,
            reason,
            links,
        } => {
            let old = previous(&id, expected_version)?;
            let mut next = Decision {
                version: old.version,
                explanation,
                reason,
                links,
            };
            if !old.same_content(&next) {
                next.version += 1;
                decisions.insert(id, next);
            }
        }
        DecisionChange::Remove {
            id,
            expected_version,
        } => {
            previous(&id, expected_version)?;
            decisions.remove(&id);
        }
    }
    Ok(())
}

fn save_new(tx: &Transaction<'_>, branch: &Branch, base_id: &str) -> Result<()> {
    let state = branch.state();
    let origin = &branch.baseline().0;
    let (parent, version) = match origin {
        Origin::Board { .. } => (None, None),
        Origin::Fork { parent } => (Some(parent.id.as_str()), Some(parent.version)),
    };
    let raw = encode(state)?;
    tx.execute(
        "INSERT INTO branch_baselines (id,project_id,board_id,parent_id,parent_version,state_json) VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO NOTHING",
        params![base_id, state.board.project_id, state.board.id, parent, version, raw],
    ).map_err(sql_err)?;
    let matches: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM branch_baselines WHERE id=? AND project_id=? AND board_id=? AND parent_id IS ? AND parent_version IS ? AND state_json=?)",
        params![base_id, state.board.project_id, state.board.id, parent, version, raw], |r| r.get(0),
    ).map_err(sql_err)?;
    if !matches {
        return Err(err("BRANCH_BASE", "创建基准的标识或内容冲突"));
    }
    tx.execute(
        "INSERT INTO branches(id,project_id,board_id,baseline_id,name,state,version,state_json) VALUES(?,?,?,?,?,'active',1,?)",
        params![branch.id(), state.board.project_id, state.board.id, base_id, branch.name(), raw],
    ).map_err(sql_err)?;
    Ok(())
}

pub(super) fn save_head(tx: &Transaction<'_>, before: &Branch, after: &Branch) -> Result<()> {
    if before.version() == after.version() {
        return Ok(());
    }
    let changed = tx
        .execute(
            "UPDATE branches SET name=?,state=?,version=?,state_json=? WHERE id=? AND version=?",
            params![
                after.name(),
                state_name(after.status()),
                after.version(),
                encode(after.state())?,
                before.id(),
                before.version()
            ],
        )
        .map_err(sql_err)?;
    if changed != 1 {
        return Err(err("BRANCH_CONFLICT", "分支版本已变化，请重新读取"));
    }
    Ok(())
}

impl Branch {
    /// Generate a new node or edge ID before including it in the board change batch.
    pub(crate) fn new_board_entity_id(&self) -> String {
        format!("{}/{}/{}", self.id(), self.version(), id())
    }
}

fn validate_new_board_ids(before: &Branch, after: &Branch) -> Result<()> {
    // Namespacing prevents independent additions from sharing a historical identity,
    // including when the client attempts to reuse an ID after deleting it.
    let prefix = format!("{}/{}/", before.id(), before.version());
    let old = &before.state().board;
    let new = &after.state().board;
    let mut added = new
        .nodes
        .keys()
        .filter(|id| !old.nodes.contains_key(*id))
        .chain(new.edges.keys().filter(|id| !old.edges.contains_key(*id)));
    if added.any(|id| {
        !id.strip_prefix(&prefix)
            .is_some_and(|suffix| uuid::Uuid::parse_str(suffix).is_ok())
    }) {
        return Err(err(
            "BRANCH_INVALID",
            "新增卡片或连线需要当前分支和版本下的新标识",
        ));
    }
    Ok(())
}

impl Store {
    pub(crate) fn create_branch(&mut self, name: String, from: CreateFrom<'_>) -> Result<Branch> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let (branch, base_id) = match from {
            CreateFrom::Board {
                project_id,
                expected_project_version,
                board_id,
                expected_board_version,
                materials,
            } => {
                let project = projects::guard(&tx, project_id, expected_project_version)?;
                require_active(&project)?;
                let board = crate::boards_store::load(&tx, board_id)?;
                if board.project_id != project_id {
                    return Err(err("BRANCH_SCOPE", "研究板不在当前项目"));
                }
                if board.version != expected_board_version {
                    return Err(err("BOARD_CONFLICT", "研究板已变化，请重新读取"));
                }
                if materials.len() > super::MAX_MATERIALS {
                    return Err(err("BRANCH_LIMIT", "方案资料超限"));
                }
                let mut records = Records::default();
                for file in materials {
                    boards::id(file)?;
                    records
                        .materials
                        .insert(file.clone(), project_material(&tx, project_id, file)?);
                }
                for reference in board
                    .nodes
                    .values()
                    .filter_map(|node| match &node.content {
                        Content::Reference { reference_id } => Some(reference_id),
                        _ => None,
                    })
                    .collect::<BTreeSet<_>>()
                {
                    records.references.insert(
                        reference.clone(),
                        capture_reference(&tx, project_id, reference, true)?,
                    );
                }
                let state = State { board, records };
                state.validate()?;
                let base_id = root_identity(&encode(&state)?);
                let branch =
                    Branch::create(id(), name, Baseline::from_board(base_id.clone(), state)?)?;
                (branch, base_id)
            }
            CreateFrom::Fork {
                parent_id,
                expected_version,
            } => {
                let parent = load(&tx, parent_id)?;
                parent.check_version(expected_version)?;
                require_active(&projects::project(&tx, &parent.state().board.project_id)?)?;
                (
                    parent.fork(id(), name)?,
                    fork_identity(parent_id, expected_version),
                )
            }
        };
        save_new(&tx, &branch, &base_id)?;
        tx.commit().map_err(sql_err)?;
        Ok(branch)
    }

    pub(crate) fn load_branch(&self, id: &str) -> Result<Branch> {
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let branch = load(&tx, id)?;
        tx.commit().map_err(sql_err)?;
        Ok(branch)
    }

    pub(crate) fn set_branch_metadata(
        &mut self,
        id: &str,
        expected_version: u64,
        name: String,
        status: Status,
    ) -> Result<Branch> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let before = load(&tx, id)?;
        require_active(&projects::project(&tx, &before.state().board.project_id)?)?;
        let after = before.set_metadata(expected_version, name, status)?;
        save_head(&tx, &before, &after)?;
        tx.commit().map_err(sql_err)?;
        Ok(after)
    }

    pub(crate) fn edit_branch(
        &mut self,
        id: &str,
        expected_version: u64,
        edit: Edit<'_>,
    ) -> Result<Branch> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let before = load(&tx, id)?;
        before.check_version(expected_version)?;
        let project = &before.state().board.project_id;
        require_active(&projects::project(&tx, project)?)?;
        if before.status() == Status::Archived {
            return Err(err("BRANCH_ARCHIVED", "请恢复分支后再编辑"));
        }
        let mut records = before.state().records.clone();
        if let Some(materials) = edit.materials {
            if materials.len() > super::MAX_MATERIALS {
                return Err(err("BRANCH_LIMIT", "方案资料超限"));
            }
            for id in materials
                .keys()
                .filter(|id| !records.materials.contains_key(*id))
            {
                boards::id(id)?;
                project_material(&tx, project, id)?;
            }
            records.materials = materials;
        }
        if let Some(references) = edit.references {
            if references.len() > super::MAX_REFERENCES {
                return Err(err("BRANCH_LIMIT", "方案引用超限"));
            }
            records.references.retain(|id, _| references.contains(id));
            for id in references {
                boards::id(id)?;
                if !records.references.contains_key(id) {
                    records
                        .references
                        .insert(id.clone(), capture_reference(&tx, project, id, false)?);
                }
            }
        }
        if let Some(change) = edit.decision {
            change_decision(&mut records.decisions, change)?;
        }
        let after = before.update(expected_version, edit.board_changes, records)?;
        validate_new_board_ids(&before, &after)?;
        save_head(&tx, &before, &after)?;
        tx.commit().map_err(sql_err)?;
        Ok(after)
    }
}

#[cfg(test)]
pub(crate) fn drop_schema(conn: &Connection) {
    super::operations::drop_schema(conn);
    conn.execute_batch("DROP TABLE IF EXISTS branches; DROP TABLE IF EXISTS branch_baselines; DELETE FROM schema_migrations WHERE version=20;").unwrap();
}

#[cfg(test)]
#[path = "branch_storage_tests.rs"]
pub(super) mod tests;

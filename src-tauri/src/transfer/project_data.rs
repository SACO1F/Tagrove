//! Project handoff. Origin identity is independent of original-byte hashes.
use super::*;
use rusqlite::Connection;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[path = "branch_data.rs"]
mod branch_data;
use branch_data::{ReferenceVersion, Scheme};
#[path = "board_data.rs"]
mod board_data;
use board_data::{reference_ids, BoardHandoff};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Origin {
    library_id: String,
    entity_id: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct FileOrigin {
    local_id: String,
    origin: Origin,
    revision: String,
    identity: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Member {
    file: usize,
    intent: String,
    state: String,
    added_at: i64,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reference {
    origin: Origin,
    file: Option<usize>,
    body: crate::evidence_refs::Body,
    origin_body: crate::evidence_refs::Body,
    note: String,
    created_at: i64,
    // A stale sender reference must remain stale even if the original is included.
    source_current: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch_source: Option<ReferenceVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    board_source: Option<ReferenceVersion>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Project {
    origin: Origin,
    name: String,
    goal: String,
    state: String,
    created_at: i64,
    omitted_members: usize,
    members: Vec<Member>,
    references: Vec<Reference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scheme: Option<Scheme>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    board: Option<BoardHandoff>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Bundle {
    files: Vec<FileOrigin>,
    projects: Vec<Project>,
}
fn setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    conn.query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
        r.get(0)
    })
    .optional()
    .map_err(sql_err)
}
fn library(conn: &Connection) -> Result<String> {
    conn.execute(
        "INSERT OR IGNORE INTO settings(key,value) VALUES('portableLibraryId',?)",
        [id()],
    )
    .map_err(sql_err)?;
    let value = setting(conn, "portableLibraryId")?.unwrap();
    uuid::Uuid::parse_str(&value).map_err(|e| err("INVALID_PACKAGE", e))?;
    Ok(value)
}
fn origin(conn: &Connection, kind: &str, entity: &str, library: &str) -> Result<Origin> {
    let key = format!("portableOrigin:{kind}:{entity}");
    match setting(conn, &key)? {
        Some(v) => serde_json::from_str(&v).map_err(|e| err("INVALID_PACKAGE", e)),
        None => Ok(Origin {
            library_id: library.into(),
            entity_id: entity.into(),
        }),
    }
}
fn save_origin(conn: &Connection, kind: &str, entity: &str, origin: &Origin) -> Result<()> {
    conn.execute(
        "INSERT INTO settings(key,value) VALUES(?,?)",
        params![
            format!("portableOrigin:{kind}:{entity}"),
            serde_json::to_string(origin).unwrap()
        ],
    )
    .map_err(sql_err)?;
    Ok(())
}
fn valid_origin(o: &Origin) -> bool {
    uuid::Uuid::parse_str(&o.library_id).is_ok()
        && !o.entity_id.is_empty()
        && o.entity_id.len() <= 128
        && !o.entity_id.chars().any(char::is_control)
}
impl Bundle {
    pub(super) fn board_originals(
        conn: &Connection,
        board: &crate::boards::Snapshot,
    ) -> Result<Value> {
        let mut query = conn.prepare("SELECT f.id, f.name FROM evidence_refs r JOIN files f ON f.id=r.file_id WHERE r.id=? AND r.project_id=? AND r.state='active' AND f.status='available' AND f.removed_at IS NULL").map_err(sql_err)?;
        let mut originals = BTreeMap::new();
        for rid in reference_ids(board) {
            let item = query
                .query_row(params![rid, board.project_id], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .optional()
                .map_err(sql_err)?;
            if let Some((id, name)) = item {
                originals.insert(id, name);
            }
        }
        Ok(json!(originals
            .into_iter()
            .map(|(id, name)| json!({"id":id,"name":name}))
            .collect::<Vec<_>>()))
    }

    pub(super) fn collect(
        conn: &Connection,
        files: &[FileRecord],
        branch_ids: &BTreeSet<String>,
        mut board: Option<crate::boards::Snapshot>,
    ) -> Result<Option<Self>> {
        let lib = library(conn)?;
        let mut graphs = if branch_ids.is_empty() {
            BTreeMap::new()
        } else {
            crate::branches::handoff::collect(conn, branch_ids)?
        };
        let indexes: HashMap<_, _> = files
            .iter()
            .enumerate()
            .map(|(i, f)| (f.id.clone(), i))
            .collect();
        let mut pids: BTreeSet<_> = graphs.keys().cloned().collect();
        if let Some(board) = &board {
            pids.insert(board.project_id.clone());
        }
        for f in files
            .iter()
            .filter(|_| branch_ids.is_empty() && board.is_none())
        {
            let mut q=conn.prepare("SELECT project_id FROM project_files WHERE file_id=? UNION SELECT project_id FROM evidence_refs WHERE file_id=? AND state='active'").map_err(sql_err)?;
            for p in q
                .query_map(params![f.id, f.id], |r| r.get::<_, String>(0))
                .map_err(sql_err)?
            {
                pids.insert(p.map_err(sql_err)?);
            }
        }
        if pids.is_empty() {
            return Ok(None);
        }
        let mut projects = vec![];
        for pid in pids {
            let selected_board = board.take();
            let selected_refs = selected_board.as_ref().map(reference_ids);
            let scheme = graphs
                .remove(&pid)
                .map(|graph| Scheme::collect(conn, &lib, graph))
                .transpose()?;
            if scheme.is_none() && selected_board.is_none() {
                let has_boards: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM boards WHERE project_id=?)",
                        [&pid],
                        |r| r.get(0),
                    )
                    .map_err(sql_err)?;
                if has_boards {
                    return Err(err(
                        "TRANSFER_BOARD_UNSUPPORTED",
                        "请显式选择交接的研究板卡片或方案分支，或使用完整备份",
                    ));
                }
                // Format 8 discovers projects through files and cannot map their extra records.
                let has_preferences: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM preference_feedback f JOIN preference_scopes s ON s.id=f.scope_id WHERE s.project_id=? AND f.decision IS NOT NULL)", [&pid], |r| r.get(0),
                ).map_err(sql_err)?;
                if has_preferences {
                    return Err(err(
                        "TRANSFER_PREFERENCE_UNSUPPORTED",
                        "当前资料包尚不支持个人偏好，请使用完整备份保存反馈",
                    ));
                }
                let has_research: bool = conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM research_runs WHERE project_id=?)",
                        [&pid],
                        |r| r.get(0),
                    )
                    .map_err(sql_err)?;
                if has_research {
                    return Err(err(
                        "TRANSFER_RESEARCH_UNSUPPORTED",
                        "请使用完整备份保存项目研究记录",
                    ));
                }
            }
            let p = crate::projects::project(conn, &pid)?;
            let mut members = vec![];
            let mut omitted_members: usize = 0;
            let mut q=conn.prepare("SELECT file_id,intent,state,added_at FROM project_files WHERE project_id=? ORDER BY file_id").map_err(sql_err)?;
            for row in q
                .query_map([&pid], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, i64>(3)?,
                    ))
                })
                .map_err(sql_err)?
            {
                let (fid, intent, state, added_at) = row.map_err(sql_err)?;
                if let Some(&file) = indexes.get(&fid) {
                    members.push(Member {
                        file,
                        intent,
                        state,
                        added_at,
                    })
                } else {
                    omitted_members += 1;
                }
            }
            let mut references = vec![];
            let mut q=conn.prepare("SELECT id,file_id,body_json,note,created_at,state,version FROM evidence_refs WHERE project_id=? AND (? OR state='active') ORDER BY id").map_err(sql_err)?;
            for row in q
                .query_map(params![pid, scheme.is_some()], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, i64>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, u64>(6)?,
                    ))
                })
                .map_err(sql_err)?
            {
                let (rid, fid, body, note, created_at, state, version) = row.map_err(sql_err)?;
                if scheme
                    .as_ref()
                    .is_some_and(|scope| !scope.refs.contains_key(&rid))
                    || selected_refs
                        .as_ref()
                        .is_some_and(|ids| !ids.contains(rid.as_str()))
                {
                    continue;
                }
                let body: crate::evidence_refs::Body =
                    serde_json::from_str(&body).map_err(|e| err("INVALID_PACKAGE", e))?;
                let file = fid.as_ref().and_then(|f| indexes.get(f)).copied();
                let (_, rev, identity) = body.source();
                let source_current = state == "active"
                    && file
                        .is_some_and(|i| files[i].revision == rev && files[i].identity == identity);
                let origin_body = setting(conn, &format!("portableRefSource:{rid}"))?
                    .map(|v| serde_json::from_str(&v))
                    .transpose()
                    .map_err(|e| err("INVALID_PACKAGE", e))?
                    .unwrap_or_else(|| body.clone());
                references.push(Reference {
                    origin: origin(conn, "ref", &rid, &lib)?,
                    file,
                    body,
                    origin_body,
                    note,
                    created_at,
                    source_current,
                    branch_source: scheme.as_ref().map(|_| ReferenceVersion {
                        local_id: rid.clone(),
                        state: state.clone(),
                        version,
                    }),
                    board_source: selected_refs.as_ref().map(|_| ReferenceVersion {
                        local_id: rid,
                        state,
                        version,
                    }),
                });
            }
            let board = selected_board
                .map(|board| BoardHandoff::collect(conn, &lib, board, &references))
                .transpose()?;
            let inherited = setting(conn, &format!("portableProjectScope:{pid}"))?
                .map(|v| v.parse::<usize>())
                .transpose()
                .map_err(|e| err("INVALID_PACKAGE", e))?
                .unwrap_or(0);
            omitted_members = omitted_members.saturating_add(inherited);
            projects.push(Project {
                origin: origin(conn, "project", &pid, &lib)?,
                name: p["name"].as_str().unwrap().into(),
                goal: if board.is_some() {
                    String::new()
                } else {
                    p["goal"].as_str().unwrap().into()
                },
                state: p["state"].as_str().unwrap().into(),
                created_at: p["createdAt"].as_i64().unwrap(),
                members,
                omitted_members,
                references,
                scheme,
                board,
            });
        }
        let files = files
            .iter()
            .map(|f| {
                Ok(FileOrigin {
                    local_id: f.id.clone(),
                    origin: origin(conn, "file", &f.id, &lib)?,
                    revision: f.revision.clone(),
                    identity: f.identity.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let bundle = Self { files, projects };
        bundle.validate(bundle.files.len(), bundle.format())?;
        Ok(Some(bundle))
    }
    pub(super) fn info(&self) -> Value {
        let mut info = json!({"projectCount":self.projects.len(),"projectMemberCount":self.projects.iter().map(|p|p.members.len()).sum::<usize>(),"evidenceRefCount":self.projects.iter().map(|p|p.references.len()).sum::<usize>(),"omittedMemberCount":self.projects.iter().map(|p|p.omitted_members).sum::<usize>(),"excerptOnlyCount":self.projects.iter().flat_map(|p|&p.references).filter(|r|r.file.is_none()).count(),"projectMetadataIncluded":true});
        if self.format() == 9 {
            let included: BTreeSet<_> = self.files.iter().map(|f| &f.local_id).collect();
            let mut heads = vec![];
            let mut missing_materials = 0;
            let mut unavailable_refs = 0;
            let mut selected = 0;
            for p in &self.projects {
                if let Some(scheme) = &p.scheme {
                    for (id, head) in &scheme.graph.branches {
                        selected += usize::from(head.selected);
                        heads.push(json!({"id":id,"name":head.name,"selected":head.selected}));
                    }
                    missing_materials += scheme
                        .materials
                        .keys()
                        .filter(|id| !included.contains(id))
                        .count();
                    unavailable_refs += scheme.refs.len()
                        - p.references.iter().filter(|r| r.source_current).count();
                }
            }
            info["selectedBranchCount"] = json!(selected);
            info["ancestorBranchCount"] = json!(heads.len() - selected);
            info["branches"] = json!(heads);
            info["missingBranchMaterialCount"] = json!(missing_materials);
            info["unavailableBranchReferenceCount"] = json!(unavailable_refs);
        }
        if self.format() == 10 {
            if let Some(board) = self.projects.first().and_then(|p| p.board.as_ref()) {
                info["boardTitle"] = json!(board.snapshot.title);
                info["boardCardCount"] = json!(board.snapshot.nodes.len());
                info["boardMissingReferenceCount"] = json!(board.missing_references.len());
            }
        }
        info
    }
    pub(super) fn format(&self) -> u32 {
        if self.projects.iter().any(|p| p.board.is_some()) {
            10
        } else if self.projects.iter().any(|p| p.scheme.is_some()) {
            9
        } else {
            8
        }
    }
    pub(super) fn validate(&self, count: usize, format: u32) -> Result<()> {
        fn text(s: &str, max: usize) -> bool {
            s.len() <= max && !s.contains('\0')
        }
        let bad = || err("INVALID_PACKAGE", "项目资料包字段、来源映射或引用无效");
        if self.files.len() != count
            || self.projects.is_empty()
            || self.projects.len() > 10000
            || (format == 10 && self.projects.len() != 1)
        {
            return Err(bad());
        }
        let mut seen = HashSet::new();
        let mut file_ids = HashSet::new();
        for f in &self.files {
            if f.local_id.is_empty()
                || f.local_id.len() > 128
                || !valid_origin(&f.origin)
                || !file_ids.insert(&f.local_id)
                || !seen.insert(f.origin.clone())
                || !text(&f.revision, 4096)
                || !text(&f.identity, 4096)
            {
                return Err(bad());
            }
        }
        let mut seen = HashSet::new();
        let mut refs = HashSet::new();
        let mut total = 0;
        let mut snapshot_budget = crate::branches::handoff::SNAPSHOT_BUDGET;
        let mut covered_files = BTreeSet::new();
        let mut selected = 0;
        let mut scoped_projects = BTreeSet::new();
        let mut board_origins = HashSet::new();
        let mut branch_origins = HashSet::new();
        for p in &self.projects {
            if !valid_origin(&p.origin)
                || (format == 9) != p.scheme.is_some()
                || (format == 10) != p.board.is_some()
                || (format == 10 && !p.goal.is_empty())
                || !seen.insert(p.origin.clone())
                || p.name.trim().is_empty()
                || p.name.chars().count() > 120
                || p.name.chars().any(char::is_control)
                || !text(&p.name, 480)
                || !text(&p.goal, 16384)
                || !["active", "archived"].contains(&p.state.as_str())
                || !valid_time(p.created_at)
                || p.omitted_members > MAX_FILES
            {
                return Err(bad());
            }
            let mut members = HashSet::new();
            for m in &p.members {
                if m.file >= count
                    || !members.insert(m.file)
                    || !text(&m.intent, 16384)
                    || ![
                        "reference",
                        "considering",
                        "adopted",
                        "rejected",
                        "sleeping",
                    ]
                    .contains(&m.state.as_str())
                    || !valid_time(m.added_at)
                {
                    return Err(bad());
                }
                covered_files.insert(m.file);
            }
            for r in &p.references {
                total += 1;
                if total > 10000
                    || !valid_origin(&r.origin)
                    || (format == 9) != r.branch_source.is_some()
                    || (format == 10) != r.board_source.is_some()
                    || !refs.insert(r.origin.clone())
                    || r.file.is_some_and(|i| i >= count)
                    || !text(&r.note, 16384)
                    || !valid_time(r.created_at)
                {
                    return Err(bad());
                }
                covered_files.extend(r.file);
                r.body.check().map_err(|_| bad())?;
                r.origin_body.check().map_err(|_| bad())?;
                if r.source_current {
                    let f = r.file.and_then(|i| self.files.get(i)).ok_or_else(bad)?;
                    let (fid, rev, identity) = r.body.source();
                    if fid != f.local_id || rev != f.revision || identity != f.identity {
                        return Err(bad());
                    }
                }
                for b in [&r.body, &r.origin_body] {
                    if serde_json::to_vec(b).map_err(|_| bad())?.len() > 60000 {
                        return Err(bad());
                    }
                }
            }
            if let Some(scheme) = &p.scheme {
                scheme.validate(p, &self.files, &mut snapshot_budget)?;
                selected += scheme
                    .graph
                    .branches
                    .values()
                    .filter(|branch| branch.selected)
                    .count();
                if !scoped_projects.insert(&scheme.graph.project)
                    || selected > crate::branches::handoff::MAX_SELECTED
                    || scheme.boards.values().any(|o| !board_origins.insert(o))
                    || scheme.branches.values().any(|o| !branch_origins.insert(o))
                {
                    return Err(bad());
                }
                covered_files.extend(
                    self.files
                        .iter()
                        .enumerate()
                        .filter(|(_, f)| scheme.materials.contains_key(&f.local_id))
                        .map(|(i, _)| i),
                );
            }
            if let Some(board) = &p.board {
                board.validate(&p.references, &self.files)?;
            }
        }
        if format == 9 && covered_files.len() != count {
            return Err(err(
                "TRANSFER_SCOPE",
                "所选原件不在这些方案关联的项目范围内",
            ));
        }
        Ok(())
    }
    pub(super) fn conflicts(&self, s: &Store) -> Result<Vec<Value>> {
        let mut found = vec![];
        let lib = setting(&s.conn, "portableLibraryId")?;
        for (kind, origins) in [
            (
                "file",
                self.files.iter().map(|f| &f.origin).collect::<Vec<_>>(),
            ),
            ("project", self.projects.iter().map(|p| &p.origin).collect()),
            (
                "ref",
                self.projects
                    .iter()
                    .flat_map(|p| p.references.iter().map(|r| &r.origin))
                    .collect(),
            ),
            (
                "board",
                self.projects
                    .iter()
                    .flat_map(|p| {
                        p.scheme
                            .iter()
                            .flat_map(|s| s.boards.values())
                            .chain(p.board.iter().map(|board| &board.origin))
                    })
                    .collect(),
            ),
            (
                "branch",
                self.projects
                    .iter()
                    .filter_map(|p| p.scheme.as_ref())
                    .flat_map(|s| s.branches.values())
                    .collect(),
            ),
        ] {
            if origins.is_empty() {
                continue;
            }
            let table = match kind {
                "file" => "files",
                "project" => "projects",
                "ref" => "evidence_refs",
                "board" => "boards",
                _ => "branches",
            };
            let mut q = s
                .conn
                .prepare(&format!(
                    "SELECT s.value FROM settings s JOIN {table} t ON s.key=? || t.id"
                ))
                .map_err(sql_err)?;
            let mut mapped = HashSet::new();
            for v in q
                .query_map([format!("portableOrigin:{kind}:")], |r| {
                    r.get::<_, String>(0)
                })
                .map_err(sql_err)?
            {
                let o: Origin = serde_json::from_str(&v.map_err(sql_err)?)
                    .map_err(|e| err("INVALID_PACKAGE", e))?;
                mapped.insert(o);
            }
            for origin in origins {
                let direct = lib.as_deref() == Some(&origin.library_id)
                    && s.conn
                        .query_row(
                            &format!("SELECT EXISTS(SELECT 1 FROM {table} WHERE id=?)"),
                            [&origin.entity_id],
                            |r| r.get::<_, bool>(0),
                        )
                        .map_err(sql_err)?;
                if direct || mapped.contains(origin) {
                    found.push(json!({"kind":kind,"origin":origin}));
                }
            }
        }
        Ok(found)
    }
    pub(super) fn import(&self, s: &Store, ids: &[String]) -> Result<()> {
        let time = now();
        let available_files: BTreeMap<_, _> = self
            .files
            .iter()
            .zip(ids)
            .map(|(file, local)| (file.local_id.as_str(), local.as_str()))
            .collect();
        for (f, fid) in self.files.iter().zip(ids) {
            save_origin(&s.conn, "file", fid, &f.origin)?;
        }
        for p in &self.projects {
            let mut remapped_refs = BTreeMap::new();
            let pid = id();
            s.conn
                .execute(
                    "INSERT INTO projects VALUES(?,?,?,?,1,?,?)",
                    params![
                        pid,
                        p.name,
                        p.goal,
                        p.state,
                        p.created_at,
                        time.max(p.created_at)
                    ],
                )
                .map_err(sql_err)?;
            save_origin(&s.conn, "project", &pid, &p.origin)?;
            s.conn
                .execute(
                    "INSERT INTO settings(key,value) VALUES(?,?)",
                    params![
                        format!("portableProjectScope:{pid}"),
                        p.omitted_members.to_string()
                    ],
                )
                .map_err(sql_err)?;
            // Imported history is not executable on the receiver. Create one local baseline.
            let after = crate::projects::project(&s.conn, &pid)?;
            crate::projects::record(&s.conn, &pid, 1, "project.create", Value::Null, after, time)?;
            for m in &p.members {
                s.conn
                    .execute(
                        "INSERT INTO project_files VALUES(?,?,?,?,1,?)",
                        params![pid, ids[m.file], m.intent, m.state, m.added_at],
                    )
                    .map_err(sql_err)?;
            }
            for r in &p.references {
                let provenance = r.branch_source.as_ref().or(r.board_source.as_ref());
                let rid = id();
                let mut body = r.body.clone();
                let fid = r.file.map(|i| ids[i].clone());
                if let Some(fid) = &fid {
                    let local = s.file(fid)?;
                    match &mut body {
                        crate::evidence_refs::Body::Text { anchor } => {
                            anchor.source.file_id = fid.clone();
                            if r.source_current {
                                anchor.source.revision = local.revision;
                                anchor.source.identity = local.identity;
                            }
                        }
                        crate::evidence_refs::Body::Image { source, .. } => {
                            source.file_id = fid.clone();
                            if r.source_current {
                                source.revision = local.revision;
                                source.identity = local.identity;
                            }
                        }
                    }
                } else {
                    // Avoid accidental resolution of sender IDs against this library.
                    match &mut body {
                        crate::evidence_refs::Body::Text { anchor } => {
                            anchor.source.file_id = format!("missing:{rid}")
                        }
                        crate::evidence_refs::Body::Image { source, .. } => {
                            source.file_id = format!("missing:{rid}")
                        }
                    }
                }
                s.conn
                    .execute(
                        "INSERT INTO evidence_refs VALUES(?,?,?,?,?,?,?,?,?)",
                        params![
                            rid,
                            pid,
                            fid,
                            serde_json::to_string(&body).unwrap(),
                            r.note,
                            provenance.map_or("active", |source| source.state.as_str()),
                            provenance.map_or(1, |source| source.version),
                            r.created_at,
                            time.max(r.created_at)
                        ],
                    )
                    .map_err(sql_err)?;
                save_origin(&s.conn, "ref", &rid, &r.origin)?;
                s.conn
                    .execute(
                        "INSERT INTO settings(key,value) VALUES(?,?)",
                        params![
                            format!("portableRefSource:{rid}"),
                            serde_json::to_string(&r.origin_body).unwrap()
                        ],
                    )
                    .map_err(sql_err)?;
                if let Some(source) = provenance {
                    remapped_refs.insert(source.local_id.clone(), rid);
                }
            }
            if let Some(scheme) = &p.scheme {
                scheme.import(&s.conn, &pid, &available_files, remapped_refs)?;
            } else if let Some(board) = &p.board {
                board.import(&s.conn, &pid, remapped_refs, time)?;
            }
        }
        Ok(())
    }
}

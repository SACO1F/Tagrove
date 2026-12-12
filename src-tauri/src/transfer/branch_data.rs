//! Format 9 mappings for selected scheme branches and their captured references.
use super::*;
use crate::{boards, branches::handoff};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ReferenceVersion {
    pub local_id: String,
    pub state: String,
    pub version: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Scheme {
    pub graph: handoff::Graph,
    pub boards: BTreeMap<String, Origin>,
    pub branches: BTreeMap<String, Origin>,
    pub materials: BTreeMap<String, Origin>,
    pub refs: BTreeMap<String, Origin>,
}

impl Scheme {
    pub(super) fn collect(conn: &Connection, lib: &str, graph: handoff::Graph) -> Result<Self> {
        let collect_origins = |kind, ids: BTreeSet<&String>| {
            ids.into_iter()
                .map(|id| Ok((id.clone(), origin(conn, kind, id, lib)?)))
                .collect::<Result<_>>()
        };
        let boards = collect_origins(
            "board",
            graph.states().map(|state| &state.board.id).collect(),
        )?;
        let branches = collect_origins("branch", graph.branches.keys().collect())?;
        let materials = collect_origins(
            "file",
            graph
                .states()
                .flat_map(|state| state.records.materials.keys())
                .collect(),
        )?;
        let refs = collect_origins(
            "ref",
            graph
                .states()
                .flat_map(|state| state.records.references.keys())
                .collect(),
        )?;
        Ok(Self {
            graph,
            boards,
            branches,
            materials,
            refs,
        })
    }

    pub(super) fn validate(
        &self,
        project: &Project,
        files: &[FileOrigin],
        budget: &mut usize,
    ) -> Result<()> {
        let bad = || err("INVALID_PACKAGE", "方案资料包身份映射或来源无效");
        self.graph.validate(budget)?;
        let expected = [
            (
                &self.boards,
                self.graph
                    .states()
                    .map(|state| &state.board.id)
                    .collect::<BTreeSet<_>>(),
            ),
            (&self.branches, self.graph.branches.keys().collect()),
            (
                &self.materials,
                self.graph
                    .states()
                    .flat_map(|state| state.records.materials.keys())
                    .collect(),
            ),
            (
                &self.refs,
                self.graph
                    .states()
                    .flat_map(|state| state.records.references.keys())
                    .collect(),
            ),
        ];
        for (map, used) in expected {
            let mut identities = HashSet::new();
            if !map.keys().eq(used)
                || map
                    .values()
                    .any(|origin| !valid_origin(origin) || !identities.insert(origin))
            {
                return Err(bad());
            }
        }
        for file in files {
            if self
                .materials
                .get(&file.local_id)
                .is_some_and(|material| material != &file.origin)
            {
                return Err(bad());
            }
        }
        let mut references = BTreeSet::new();
        for r in &project.references {
            let meta = r.branch_source.as_ref().ok_or_else(bad)?;
            if !references.insert(&meta.local_id)
                || self.refs.get(&meta.local_id) != Some(&r.origin)
                || !["active", "deleted"].contains(&meta.state.as_str())
                || (meta.state != "active" && r.source_current)
                || r.file
                    .is_some_and(|index| r.body.source().0 != files[index].local_id)
            {
                return Err(bad());
            }
            boards::version(meta.version).map_err(|_| bad())?;
        }
        Ok(())
    }

    pub(super) fn import(
        &self,
        conn: &Connection,
        project: &str,
        available_files: &BTreeMap<&str, &str>,
        mut refs: BTreeMap<String, String>,
    ) -> Result<()> {
        let boards = handoff::allocate(self.boards.keys().cloned());
        let branches = handoff::allocate(self.branches.keys().cloned());
        let mut files = BTreeMap::new();
        for (sender, origin) in &self.materials {
            let local = if let Some(local) = available_files.get(sender.as_str()) {
                local.to_string()
            } else {
                let missing = format!("missing:{}", id());
                save_origin(conn, "file", &missing, origin)?;
                missing
            };
            files.insert(sender.clone(), local);
        }
        for (sender, origin) in &self.refs {
            if !refs.contains_key(sender) {
                let missing = format!("missing:{}", id());
                save_origin(conn, "ref", &missing, origin)?;
                refs.insert(sender.clone(), missing);
            }
        }
        self.graph
            .import(conn, project, &boards, &branches, &files, &refs)?;
        for (kind, local, origins) in [
            ("board", &boards, &self.boards),
            ("branch", &branches, &self.branches),
        ] {
            for (sender, id) in local {
                save_origin(conn, kind, id, &origins[sender])?;
            }
        }
        Ok(())
    }
}

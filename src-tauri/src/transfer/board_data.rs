//! Format 10 stores one explicitly selected research-board graph.
use super::*;
use crate::boards::{self, Content, Snapshot};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BoardHandoff {
    pub origin: Origin,
    pub snapshot: Snapshot,
    pub missing_references: BTreeMap<String, Origin>,
}

pub(super) fn reference_ids(board: &Snapshot) -> BTreeSet<&str> {
    board
        .nodes
        .values()
        .filter_map(|node| match &node.content {
            Content::Reference { reference_id } => Some(reference_id.as_str()),
            _ => None,
        })
        .collect()
}

impl BoardHandoff {
    pub(super) fn collect(
        conn: &Connection,
        library_id: &str,
        snapshot: Snapshot,
        references: &[Reference],
    ) -> Result<Self> {
        let present: BTreeSet<_> = references
            .iter()
            .filter_map(|r| {
                r.board_source
                    .as_ref()
                    .map(|source| source.local_id.as_str())
            })
            .collect();
        let missing_references = reference_ids(&snapshot)
            .difference(&present)
            .map(|id| Ok((id.to_string(), origin(conn, "ref", id, library_id)?)))
            .collect::<Result<_>>()?;
        Ok(Self {
            origin: origin(conn, "board", &snapshot.id, library_id)?,
            snapshot,
            missing_references,
        })
    }

    pub(super) fn validate(&self, references: &[Reference], files: &[FileOrigin]) -> Result<()> {
        let bad = || err("INVALID_PACKAGE", "研究板资料包的卡片或引用映射无效");
        self.snapshot.validate().map_err(|_| bad())?;
        if self.snapshot.nodes.is_empty() || !valid_origin(&self.origin) {
            return Err(bad());
        }
        let mut ids = BTreeSet::new();
        let mut origins = HashSet::new();
        let mut used_files = HashSet::new();
        for reference in references {
            let source = reference.board_source.as_ref().ok_or_else(bad)?;
            if source.state != "active"
                || !ids.insert(source.local_id.as_str())
                || !origins.insert(&reference.origin)
            {
                return Err(bad());
            }
            boards::version(source.version).map_err(|_| bad())?;
            if let Some(index) = reference.file {
                if reference.body.source().0 != files[index].local_id {
                    return Err(bad());
                }
                used_files.insert(index);
            }
        }
        for (id, origin) in &self.missing_references {
            if !ids.insert(id.as_str()) || !valid_origin(origin) || !origins.insert(origin) {
                return Err(bad());
            }
        }
        if ids != reference_ids(&self.snapshot) {
            return Err(bad());
        }
        if used_files.len() != files.len() {
            return Err(err("TRANSFER_SCOPE", "只能随附所选卡片引用的原件"));
        }
        Ok(())
    }

    pub(super) fn import(
        &self,
        conn: &Connection,
        project: &str,
        mut refs: BTreeMap<String, String>,
        time: i64,
    ) -> Result<()> {
        for (sender, origin) in &self.missing_references {
            let missing = format!("missing:{}", id());
            save_origin(conn, "ref", &missing, origin)?;
            refs.insert(sender.clone(), missing);
        }
        let before = Snapshot::empty(id(), project.to_string(), self.snapshot.title.clone())?;
        let mut after = self.snapshot.clone();
        after.id = before.id.clone();
        after.project_id = project.to_owned();
        after.version = 1;
        for node in after.nodes.values_mut() {
            node.version = 1;
            if let Content::Reference { reference_id } = &mut node.content {
                *reference_id = refs
                    .get(reference_id)
                    .ok_or_else(|| err("INVALID_PACKAGE", "缺少研究板引用映射"))?
                    .clone();
            }
        }
        for edge in after.edges.values_mut() {
            edge.version = 1;
        }
        after.validate()?;
        conn.execute(
            "INSERT INTO boards VALUES(?,?,?,?,?,?)",
            params![
                after.id,
                after.project_id,
                after.title,
                after.version,
                time,
                time
            ],
        )
        .map_err(sql_err)?;
        crate::boards_store::persist(conn, &before, &after)?;
        save_origin(conn, "board", &after.id, &self.origin)?;
        Ok(())
    }
}

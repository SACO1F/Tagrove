//! Pure branch mutations and three-way comparison. The storage adapter must verify
//! project membership and capture reference summaries before constructing these inputs.
//! It must allocate unique IDs for new entities and serialize writes per branch ID.
use crate::{
    boards::{self, Content, Snapshot},
    decisions::{Decision, Link, MAX_DECISIONS, MAX_DECISION_BYTES},
    model::{err, Result},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{self, Write},
    iter,
    sync::Arc,
};

const MAX_MATERIALS: usize = 1000;
const MAX_REFERENCES: usize = 1000;
const MAX_SNAPSHOT_BYTES: usize = 2 * 1024 * 1024;
const MAX_BRANCH_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Judgment {
    Reference,
    Adopted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Material {
    pub intent: String,
    pub judgment: Judgment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reference {
    pub version: u64,
    pub summary: String,
}

/// Live resolution is supplied by the host and never stored or diffed as history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Availability {
    Current,
    NeedsReview,
    SourceMissing,
    ReferenceMissing,
    Unverifiable,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReferenceView<'a> {
    pub captured: &'a Reference,
    pub availability: Availability,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Records {
    pub materials: BTreeMap<String, Material>,
    pub references: BTreeMap<String, Reference>,
    pub decisions: BTreeMap<String, Decision>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    pub board: Snapshot,
    pub records: Records,
}

impl State {
    pub(crate) fn validate(&self) -> Result<()> {
        self.board.validate()?;
        let records = &self.records;
        if records.materials.len() > MAX_MATERIALS
            || records.references.len() > MAX_REFERENCES
            || records.decisions.len() > MAX_DECISIONS
        {
            return Err(err("BRANCH_LIMIT", "分支资料、引用或取舍数量超限"));
        }
        for (id, material) in &records.materials {
            boards::id(id)?;
            boards::text(&material.intent, 16 * 1024)?;
        }
        for (id, reference) in &records.references {
            boards::id(id)?;
            boards::version(reference.version)?;
            boards::text(&reference.summary, 4096)?;
        }
        for node in self.board.nodes.values() {
            if let Content::Reference { reference_id } = &node.content {
                if !records.references.contains_key(reference_id) {
                    return Err(missing_reference(reference_id));
                }
            }
        }
        for (id, decision) in &records.decisions {
            boards::id(id)?;
            decision.validate()?;
            for link in &decision.links {
                self.require_link(link)?;
            }
        }
        check_bytes(&records.decisions, MAX_DECISION_BYTES, "取舍内容超限")?;
        check_bytes(self, MAX_SNAPSHOT_BYTES, "分支快照内容超限")
    }

    fn require_link(&self, link: &Link) -> Result<()> {
        let (exists, kind, id) = match link {
            Link::Material(id) => (self.records.materials.contains_key(id), "资料", id),
            Link::Reference(id) => (self.records.references.contains_key(id), "引用", id),
        };
        if !exists {
            return Err(err("BRANCH_DEPENDENCY", format!("分支缺少{kind} {id}")));
        }
        Ok(())
    }

    pub(crate) fn reference_view(
        &self,
        reference_id: &str,
        availability: Availability,
    ) -> Option<ReferenceView<'_>> {
        self.records
            .references
            .get(reference_id)
            .map(|captured| ReferenceView {
                captured,
                availability,
            })
    }
}

fn check_bytes(value: &impl Serialize, limit: usize, message: &str) -> Result<()> {
    struct Budget(usize);
    impl Write for Budget {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_sub(bytes.len())
                .ok_or(io::ErrorKind::WriteZero)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Budget(limit), value).map_err(|_| err("BRANCH_LIMIT", message))
}

fn missing_reference(id: &str) -> String {
    err("BRANCH_DEPENDENCY", format!("分支缺少引用 {id}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Status {
    Active,
    Archived,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Baseline(Origin);

#[derive(Debug, PartialEq)]
enum Origin {
    Board { id: String, state: Arc<State> },
    Fork { parent: Revision },
}

impl Baseline {
    /// Reuse the identity when multiple branches are created from this saved state.
    pub(crate) fn from_board(id: String, state: State) -> Result<Arc<Self>> {
        boards::id(&id)?;
        state.validate()?;
        Ok(Arc::new(Self(Origin::Board {
            id,
            state: Arc::new(state),
        })))
    }

    pub(crate) fn state(&self) -> &State {
        match &self.0 {
            Origin::Board { state, .. } => state,
            Origin::Fork { parent } => &parent.state,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Branch {
    name: String,
    status: Status,
    head: Revision,
}

#[derive(Clone, Debug, PartialEq)]
struct Revision {
    id: String,
    version: u64,
    baseline: Arc<Baseline>,
    state: Arc<State>,
}

impl Branch {
    pub(crate) fn create(id: String, name: String, baseline: Arc<Baseline>) -> Result<Self> {
        boards::id(&id)?;
        boards::title(&name)?;
        let state = match &baseline.0 {
            Origin::Board { state, .. } => Arc::clone(state),
            Origin::Fork { parent } => {
                let mut lineage = parent.lineage();
                if lineage.clone().count() > MAX_BRANCH_DEPTH {
                    return Err(err("BRANCH_LIMIT", "分支层级超限"));
                }
                if lineage.any(|point| matches!(point, Point::Branch(b) if b.id == id)) {
                    return Err(err("BRANCH_INVALID", "分支标识与祖先重复"));
                }
                Arc::clone(&parent.state)
            }
        };
        Ok(Self {
            name,
            status: Status::Active,
            head: Revision {
                id,
                version: 1,
                baseline,
                state,
            },
        })
    }

    pub(crate) fn fork(&self, id: String, name: String) -> Result<Self> {
        Self::create(
            id,
            name,
            Arc::new(Baseline(Origin::Fork {
                parent: self.head.clone(),
            })),
        )
    }

    pub(crate) fn state(&self) -> &State {
        &self.head.state
    }

    pub(crate) fn id(&self) -> &str {
        &self.head.id
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn status(&self) -> Status {
        self.status
    }

    pub(crate) fn baseline(&self) -> &Baseline {
        &self.head.baseline
    }

    pub(crate) fn version(&self) -> u64 {
        self.head.version
    }

    pub(crate) fn set_metadata(
        &self,
        expected_version: u64,
        name: String,
        status: Status,
    ) -> Result<Self> {
        self.check_version(expected_version)?;
        boards::title(&name)?;
        if self.status == Status::Archived && self.name != name {
            return Err(err("BRANCH_ARCHIVED", "请恢复分支后再修改名称"));
        }
        if self.name == name && self.status == status {
            return Ok(self.clone());
        }
        Ok(Self {
            name,
            status,
            head: Revision {
                version: self.next_version()?,
                ..self.head.clone()
            },
            ..self.clone()
        })
    }

    /// The research-board planner applies the same geometry and version rules as the main board.
    pub(crate) fn update(
        &self,
        expected_version: u64,
        board_changes: Option<&[u8]>,
        records: Records,
    ) -> Result<Self> {
        self.check_version(expected_version)?;
        if self.status == Status::Archived {
            return Err(err("BRANCH_ARCHIVED", "请恢复分支后再编辑"));
        }
        let board = match board_changes {
            Some(input) => boards::plan(&self.state().board, input, |_, reference_id| {
                if records.references.contains_key(reference_id) {
                    Ok(())
                } else {
                    Err(missing_reference(reference_id))
                }
            })?,
            None => self.state().board.clone(),
        };
        let state = State { board, records };
        state.validate()?;
        for (id, decision) in &state.records.decisions {
            let version = match self.state().records.decisions.get(id) {
                Some(old) if old.same_content(decision) => old.version,
                Some(old) => old.version + 1,
                None => 1,
            };
            if decision.version != version {
                return Err(err("BRANCH_CONFLICT", format!("取舍版本无效 {id}")));
            }
        }
        if state == *self.state() {
            return Ok(self.clone());
        }
        Ok(Self {
            head: Revision {
                version: self.next_version()?,
                state: Arc::new(state),
                ..self.head.clone()
            },
            ..self.clone()
        })
    }

    fn check_version(&self, expected_version: u64) -> Result<()> {
        if self.version() != expected_version {
            return Err(err("BRANCH_CONFLICT", "分支版本已变化，请重新读取"));
        }
        Ok(())
    }

    fn next_version(&self) -> Result<u64> {
        let version = self.version() + 1;
        boards::version(version)?;
        Ok(version)
    }
}

impl Revision {
    fn lineage(&self) -> impl Iterator<Item = Point<'_>> + Clone {
        iter::successors(Some(Point::Branch(self)), Point::previous)
    }
}

#[derive(Clone, Copy)]
enum Point<'a> {
    Board(&'a str, &'a State),
    Branch(&'a Revision),
}

impl<'a> Point<'a> {
    fn previous(&self) -> Option<Self> {
        let Self::Branch(branch) = self else {
            return None;
        };
        Some(match &branch.baseline.0 {
            Origin::Board { id, state } => Self::Board(id, state),
            Origin::Fork { parent } => Self::Branch(parent),
        })
    }
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) enum Basis<'a> {
    Board(&'a str),
    Branch { id: &'a str, version: u64 },
}

fn common_base<'a>(source: &'a Branch, target: &'a Branch) -> Result<(Basis<'a>, &'a State)> {
    for left in source.head.lineage() {
        for right in target.head.lineage() {
            match (left, right) {
                (Point::Branch(a), Point::Branch(b)) if a.id == b.id => {
                    let same_baseline =
                        Arc::ptr_eq(&a.baseline, &b.baseline) || a.baseline == b.baseline;
                    if !same_baseline || (a.version == b.version && a != b) {
                        return Err(err("BRANCH_BASE", "分支历史与标识不一致"));
                    }
                    // History for each branch ID is linear. The earlier captured revision
                    // precedes both branches even when they forked that parent at different times.
                    let common = if a.version <= b.version { a } else { b };
                    return Ok((
                        Basis::Branch {
                            id: &common.id,
                            version: common.version,
                        },
                        &common.state,
                    ));
                }
                (Point::Board(a, base), Point::Board(b, other)) if a == b => {
                    if base != other {
                        return Err(err("BRANCH_BASE", "基准标识对应不同的快照"));
                    }
                    return Ok((Basis::Board(a), base));
                }
                _ => {}
            }
        }
    }
    Err(err("BRANCH_BASE", "方案分支没有共同基准"))
}

#[path = "branch_diff.rs"]
pub(crate) mod diff;

#[path = "branch_merge.rs"]
pub(crate) mod merge;

#[path = "branch_operations.rs"]
pub(crate) mod operations;

#[path = "branch_commands.rs"]
pub(crate) mod commands;

#[path = "branch_handoff.rs"]
pub(crate) mod handoff;

#[path = "branch_storage.rs"]
pub(crate) mod storage;

#[cfg(test)]
#[path = "branches_tests.rs"]
mod tests;

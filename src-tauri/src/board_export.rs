//! Read-only snapshot and portable source list for a research-board reading package.
use crate::{
    anchors::{Range, Target},
    boards::{Content, Snapshot},
    db::Store,
    evidence_refs::{self, Body, Rect},
    model::{err, sql_err, Result},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::ErrorKind,
};

#[path = "board_export_package.rs"]
mod package;
pub(crate) use package::WriteRequest;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    pub(crate) board_id: String,
    pub(crate) expected_version: u64,
    #[serde(default)]
    scope: Scope,
    publication: Option<Publication>,
}

const HTML_DOCUMENT: &str = "index.html";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    #[serde(skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    license: Option<String>,
}

impl Publication {
    fn checked(&self) -> Result<Self> {
        Ok(Self {
            author: publication_text(self.author.as_deref(), 120, false)?,
            license: publication_text(self.license.as_deref(), 2000, true)?,
        })
    }
}

fn publication_text(value: Option<&str>, limit: usize, multiline: bool) -> Result<Option<String>> {
    let Some(value) = value else { return Ok(None) };
    let allowed = |ch: char| !ch.is_control() || (multiline && matches!(ch, '\n' | '\r' | '\t'));
    if value.chars().count() > limit || !value.chars().all(allowed) {
        return Err(err("INVALID_INPUT", "署名或许可说明的长度或格式无效"));
    }
    let value = value.trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Scope {
    WholeBoard {},
    Cards { node_ids: Vec<String> },
}

impl Default for Scope {
    fn default() -> Self {
        Self::WholeBoard {}
    }
}

impl Scope {
    fn project(&self, board: &mut Snapshot) -> Result<Option<BTreeSet<String>>> {
        match self {
            Self::WholeBoard {} => Ok(None),
            Self::Cards { node_ids } => board.select_cards(node_ids).map(Some),
        }
    }
}

#[derive(Serialize)]
pub(crate) struct ExportSnapshot {
    board: Snapshot,
    manifest: Manifest,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format: &'static str,
    version: u8,
    board_id: String,
    board_version: u64,
    document: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    html_document: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    publication: Option<Publication>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selected_node_ids: Option<BTreeSet<String>>,
    sources: BTreeMap<String, Source>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    images: BTreeMap<String, package::Asset>,
}

#[derive(Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Source {
    ReferenceMissing,
    Saved {
        availability: Availability,
        reference_version: i64,
        source_name: Option<String>,
        source_revision: String,
        note: String,
        excerpt: Excerpt,
        #[serde(skip)]
        image: Option<ImageInput>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
enum Availability {
    Current,
    SourceMissing,
    NeedsReview,
    Unverifiable,
}

impl Availability {
    fn label(&self) -> &'static str {
        match self {
            Self::Current => "已核验",
            Self::SourceMissing => "原件缺失",
            Self::NeedsReview => "来源待核对",
            Self::Unverifiable => "暂时无法验证",
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Excerpt {
    Text {
        quote: String,
        target: Target,
        range: Range,
    },
    Image {
        rect: Rect,
    },
}

struct ImageInput {
    path: String,
    revision: String,
    identity: String,
}

impl Store {
    pub(crate) fn board_export_snapshot(&self, request: &Request) -> Result<ExportSnapshot> {
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let mut board = crate::boards_store::load(&tx, &request.board_id)?;
        if board.version != request.expected_version {
            return Err(err("BOARD_CONFLICT", "研究板已变化，请刷新后再导出"));
        }

        let selected_node_ids = request.scope.project(&mut board)?;
        let publication = request
            .publication
            .as_ref()
            .map(Publication::checked)
            .transpose()?;
        let mut sources = BTreeMap::new();
        for node in board.nodes.values() {
            if let Content::Reference { reference_id } = &node.content {
                if !sources.contains_key(reference_id) {
                    sources.insert(
                        reference_id.clone(),
                        self.board_export_source(reference_id)?,
                    );
                }
            }
        }
        let manifest = Manifest {
            format: "shiqian-research-board",
            version: 1,
            board_id: board.id.clone(),
            board_version: board.version,
            document: "README.md",
            html_document: publication.as_ref().map(|_| HTML_DOCUMENT),
            publication,
            selected_node_ids,
            sources,
            images: BTreeMap::new(),
        };
        tx.commit().map_err(sql_err)?;
        Ok(ExportSnapshot { board, manifest })
    }

    fn board_export_source(&self, id: &str) -> Result<Source> {
        let saved = match evidence_refs::snapshot(&self.conn, id) {
            Ok(saved) if saved["state"] == "active" => saved,
            Ok(_) => return Ok(Source::ReferenceMissing),
            Err(e) if e.starts_with("EVIDENCE_NOT_FOUND:") => return Ok(Source::ReferenceMissing),
            Err(e) => return Err(e),
        };
        let body: Body =
            serde_json::from_value(saved["body"].clone()).map_err(|e| err("BACKUP_INVALID", e))?;
        body.check()?;
        let (file_id, revision, _) = body.source();
        let (availability, file) = if saved["fileId"].as_str() != Some(file_id) {
            (Availability::SourceMissing, None)
        } else {
            match self.file_metadata(file_id) {
                Ok(file) => {
                    let availability = match self.evidence_current(&body, true) {
                        Ok(()) => Availability::Current,
                        Err(e) if e.starts_with("DATABASE_ERROR:") => return Err(e),
                        Err(e) => {
                            if file.status == "missing"
                                || std::fs::metadata(&file.path)
                                    .is_err_and(|error| error.kind() == ErrorKind::NotFound)
                            {
                                Availability::SourceMissing
                            } else if e.starts_with("ANCHOR_STALE:") && file.status == "available" {
                                Availability::NeedsReview
                            } else {
                                Availability::Unverifiable
                            }
                        }
                    };
                    (availability, Some(file))
                }
                Err(e) if e.starts_with("FILE_NOT_FOUND:") => (Availability::SourceMissing, None),
                Err(e) => return Err(e),
            }
        };
        let source_name = file.as_ref().map(|file| file.name.clone());
        let image = match (&availability, &body, file) {
            (Availability::Current, Body::Image { .. }, Some(file)) => Some(ImageInput {
                path: file.path,
                revision: file.revision,
                identity: file.identity,
            }),
            _ => None,
        };
        let source_revision = revision.to_owned();
        let excerpt = match body {
            Body::Text { anchor } => Excerpt::Text {
                quote: anchor.quote,
                target: anchor.target,
                range: anchor.range,
            },
            Body::Image { rect, .. } => Excerpt::Image { rect },
        };
        Ok(Source::Saved {
            availability,
            reference_version: saved["version"]
                .as_i64()
                .ok_or_else(|| err("BACKUP_INVALID", "引用版本无效"))?,
            source_name,
            source_revision,
            note: saved["note"]
                .as_str()
                .ok_or_else(|| err("BACKUP_INVALID", "引用备注无效"))?
                .to_owned(),
            excerpt,
            image,
        })
    }
}

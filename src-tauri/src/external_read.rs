//! Desktop-side read service for a trusted project grant. Transport is added separately.
use crate::{
    boards,
    db::Store,
    evidence_refs::Body,
    model::{err, FileRecord, Query, Result},
    projects,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_REQUEST_BYTES: usize = 8 * 1024;
const MAX_REPLY_BYTES: usize = 64 * 1024;
const MAX_PAGE: u32 = 50;
const MAX_OFFSET: u32 = 10_000;

/// The desktop host supplies both IDs from its authorization state.
pub(crate) struct ProjectGrant<'a> {
    pub library_id: &'a str,
    pub project_id: &'a str,
}

#[derive(Deserialize)]
#[serde(
    tag = "tool",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Request {
    SearchLibrary(Search),
    GetFileSummary(File),
    GetEvidenceRef(Evidence),
    GetProjectContext(Context),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Search {
    project_id: String,
    text: String,
    limit: u32,
    #[serde(default)]
    offset: u32,
    max_bytes: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    project_id: String,
    file_id: String,
    max_bytes: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Evidence {
    project_id: String,
    reference_id: String,
    max_bytes: usize,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Context {
    project_id: String,
    limit: u32,
    #[serde(default)]
    offset: u32,
    max_bytes: usize,
}

impl Request {
    fn scope(&self) -> (&str, usize) {
        match self {
            Self::SearchLibrary(q) => (&q.project_id, q.max_bytes),
            Self::GetFileSummary(q) => (&q.project_id, q.max_bytes),
            Self::GetEvidenceRef(q) => (&q.project_id, q.max_bytes),
            Self::GetProjectContext(q) => (&q.project_id, q.max_bytes),
        }
    }
}

fn invalid(message: &str) -> String {
    err("MCP_INVALID_INPUT", message)
}

fn denied() -> String {
    err("MCP_SCOPE_DENIED", "当前授权未开放此项目")
}

fn unavailable() -> String {
    err("MCP_NOT_FOUND", "此项目中没有可读取的记录")
}

fn read_failed<T>(_: T) -> String {
    err("MCP_READ_FAILED", "桌面资料库读取失败")
}

fn check_id(id: &str) -> Result<()> {
    boards::id(id).map_err(|_| invalid("标识无效"))
}

fn check_page(limit: u32, offset: u32) -> Result<()> {
    if !(1..=MAX_PAGE).contains(&limit) || offset > MAX_OFFSET {
        return Err(invalid("分页超出支持范围"));
    }
    Ok(())
}

fn require_member(conn: &Connection, project_id: &str, file_id: &str) -> Result<()> {
    let exists = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM project_files pf JOIN files f ON f.id=pf.file_id
         WHERE pf.project_id=? AND pf.file_id=? AND f.removed_at IS NULL)",
            params![project_id, file_id],
            |r| r.get::<_, bool>(0),
        )
        .map_err(read_failed)?;
    if !exists {
        return Err(unavailable());
    }
    Ok(())
}

fn file_summary(file: &FileRecord) -> Value {
    json!({
        "fileId":file.id,"name":file.name,"kind":file.kind,
        "status":file.status,"bytes":file.bytes,"version":file.version,
    })
}

impl Store {
    pub(crate) fn external_read(&self, grant: &ProjectGrant<'_>, bytes: &[u8]) -> Result<Vec<u8>> {
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(invalid("请求字节数超限"));
        }
        let request: Request =
            serde_json::from_slice(bytes).map_err(|_| invalid("只读工具或参数无效"))?;
        let (project_id, budget) = request.scope();
        check_id(project_id)?;
        if !(128..=MAX_REPLY_BYTES).contains(&budget) {
            return Err(invalid("响应字节预算须为 128 至 65536"));
        }
        if project_id != grant.project_id {
            return Err(denied());
        }
        let tx = self.conn.unchecked_transaction().map_err(read_failed)?;
        let library_id: String = tx
            .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
                r.get(0)
            })
            .map_err(read_failed)?;
        if library_id != grant.library_id {
            return Err(denied());
        }
        let project = projects::project(&tx, project_id).map_err(|e| {
            if e.starts_with("PROJECT_NOT_FOUND:") {
                unavailable()
            } else {
                read_failed(e)
            }
        })?;
        let result = match &request {
            Request::SearchLibrary(q) => {
                check_page(q.limit, q.offset)?;
                if q.text.len() > 512
                    || q.text.contains('\0')
                    || q.text.split_whitespace().count() > 24
                {
                    return Err(invalid("检索文字超限或包含无效字符"));
                }
                let query = Query {
                    text: q.text.clone(),
                    search_mode: "metadata".into(),
                    sort: "name".into(),
                    direction: "asc".into(),
                    offset: q.offset as usize,
                    limit: q.limit as usize,
                    ..Query::default()
                };
                let (files, total, _) = self
                    .query_rows(&query, Some(project_id))
                    .map_err(read_failed)?;
                let has_more = i64::from(q.offset) + (files.len() as i64) < total;
                json!({"projectId":project_id,"files":files.iter().map(file_summary).collect::<Vec<_>>(),
                    "total":total,"hasMore":has_more,"offset":q.offset})
            }
            Request::GetFileSummary(q) => {
                check_id(&q.file_id)?;
                require_member(&tx, project_id, &q.file_id)?;
                let file = self.file_metadata(&q.file_id).map_err(read_failed)?;
                json!({"projectId":project_id,"file":file_summary(&file)})
            }
            Request::GetEvidenceRef(q) => {
                check_id(&q.reference_id)?;
                evidence(self, project_id, &q.reference_id)?
            }
            Request::GetProjectContext(q) => {
                check_page(q.limit, q.offset)?;
                project_context(&tx, project_id, &project, q)?
            }
        };
        let reply = serde_json::to_vec(&result).map_err(read_failed)?;
        if reply.len() > budget {
            return Err(err("MCP_RESPONSE_LIMIT", "结果超出请求的字节预算"));
        }
        tx.commit().map_err(read_failed)?;
        Ok(reply)
    }
}

fn evidence(store: &Store, project_id: &str, id: &str) -> Result<Value> {
    let (file_id, raw, version): (String, String, i64) = store
        .conn
        .query_row(
            "SELECT file_id,body_json,version FROM evidence_refs
         WHERE project_id=? AND id=? AND state='active' AND file_id IS NOT NULL",
            params![project_id, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(read_failed)?
        .ok_or_else(unavailable)?;
    require_member(&store.conn, project_id, &file_id)?;
    let body: Body = serde_json::from_str(&raw).map_err(read_failed)?;
    body.check().map_err(read_failed)?;
    if body.source().0 != file_id {
        return Err(unavailable());
    }
    let validity = match store.evidence_current(&body, true) {
        Ok(()) => "current",
        Err(e) if e.starts_with("ANCHOR_STALE:") => "needs_review",
        Err(_) => "unverifiable",
    };
    let locator = match body {
        Body::Text { anchor } => {
            json!({"kind":"text","target":anchor.target,"range":anchor.range,"quote":anchor.quote})
        }
        Body::Image { rect, .. } => json!({"kind":"image","rect":rect}),
    };
    Ok(
        json!({"projectId":project_id,"referenceId":id,"fileId":file_id,
        "version":version,"validity":validity,"locator":locator}),
    )
}

fn project_context(
    conn: &Connection,
    project_id: &str,
    project: &Value,
    q: &Context,
) -> Result<Value> {
    let mut stmt = conn.prepare(
        "SELECT e.id,e.file_id,e.version FROM evidence_refs e
         JOIN project_files pf ON pf.project_id=e.project_id AND pf.file_id=e.file_id
         JOIN files f ON f.id=pf.file_id
         WHERE e.project_id=? AND e.state='active' AND f.removed_at IS NULL
           AND e.file_id=COALESCE(json_extract(e.body_json,'$.source.fileId'),json_extract(e.body_json,'$.anchor.source.fileId'))
         ORDER BY e.id LIMIT ? OFFSET ?",
    ).map_err(read_failed)?;
    let mut references = stmt.query_map(params![project_id, q.limit + 1, q.offset], |r| {
        Ok(json!({"referenceId":r.get::<_, String>(0)?,"fileId":r.get::<_, String>(1)?,"version":r.get::<_, i64>(2)?}))
    }).map_err(read_failed)?.collect::<rusqlite::Result<Vec<_>>>().map_err(read_failed)?;
    let has_more = references.len() > q.limit as usize;
    references.truncate(q.limit as usize);
    Ok(json!({
        "project":{"projectId":project_id,"name":project["name"],"goal":project["goal"],
            "state":project["state"],"version":project["version"]},
        "references":references,"hasMore":has_more,"offset":q.offset,
    }))
}

#[cfg(test)]
#[path = "external_read_tests.rs"]
mod tests;

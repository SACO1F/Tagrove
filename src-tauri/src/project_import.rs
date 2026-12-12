//! Preview a bounded, fixed membership snapshot; commit rechecks it in one transaction.
use crate::{
    db::Store,
    model::*,
    projects::{guard, member, project, record},
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
const LIMIT: usize = 1000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Source {
    Selection { ids: Vec<String> },
    Collection { id: String },
    Tag { id: String },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Request {
    project_id: String,
    source: Source,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Commit {
    project_id: String,
    source: Source,
    expected_version: i64,
    fingerprint: String,
}

fn preview(s: &Store, q: &Request) -> Result<Value> {
    let p = project(&s.conn, &q.project_id)?;
    let (mut files, source_snapshot) = match &q.source {
        Source::Selection { ids } => {
            if ids.is_empty() || ids.len() > LIMIT {
                return Err(err("PROJECT_IMPORT_LIMIT", "每次请选择 1～1000 份资料"));
            }
            let mut files = vec![];
            let mut seen = HashSet::new();
            for id in ids {
                if seen.insert(id) {
                    files.push(json!(s.file_metadata(id)?));
                }
            }
            (files, json!(q.source))
        }
        source => {
            let (mut query, snapshot) = match source {
                Source::Collection { id } => {
                    let raw: Option<String> = s
                        .conn
                        .query_row(
                            "SELECT value FROM settings WHERE key='savedCollections'",
                            [],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(sql_err)?;
                    let all: Vec<Value> = serde_json::from_str(raw.as_deref().unwrap_or("[]"))
                        .map_err(|e| err("INVALID_INPUT", e))?;
                    let c = all
                        .into_iter()
                        .find(|c| c["id"].as_str() == Some(id))
                        .ok_or_else(|| {
                            err("PROJECT_SOURCE_CHANGED", "集合已删除，请重新选择来源")
                        })?;
                    let query: Query = serde_json::from_value(c["query"].clone())
                        .map_err(|e| err("INVALID_INPUT", e))?;
                    (query, c)
                }
                Source::Tag { id } => {
                    let tag = s.tags()?.into_iter().find(|t| t.id == *id).ok_or_else(|| {
                        err("PROJECT_SOURCE_CHANGED", "标签已删除，请重新选择来源")
                    })?;
                    (
                        Query {
                            scope: "all".into(),
                            include: vec![id.clone()],
                            mode: "all".into(),
                            sort: "name".into(),
                            direction: "asc".into(),
                            ..Default::default()
                        },
                        json!(tag),
                    )
                }
                _ => unreachable!(),
            };
            if !query.semantic_session.is_empty() || query.search_mode == "semantic" {
                return Err(err(
                    "COLLECTION_SEMANTIC",
                    "临时语义会话不能作为项目导入来源",
                ));
            }
            // Check tag identities, including saved collections whose tags were removed.
            for tid in query.include.iter().chain(query.exclude.iter()) {
                let exists: i64 = s
                    .conn
                    .query_row("SELECT COUNT(*) FROM tags WHERE id=?", [tid], |r| r.get(0))
                    .map_err(sql_err)?;
                if exists != 1 {
                    return Err(err("PROJECT_SOURCE_CHANGED", "来源标签已变化，请重新预览"));
                }
            }
            query.offset = 0;
            query.limit = 100;
            query.sort = "name".into();
            query.direction = "asc".into();
            let mut files = vec![];
            loop {
                let page = s.query(&query)?;
                if page["total"].as_u64().unwrap_or(0) > LIMIT as u64 {
                    return Err(err(
                        "PROJECT_IMPORT_LIMIT",
                        "来源超过 1000 份资料，请缩小集合或标签范围后重试",
                    ));
                }
                let rows = page["files"]
                    .as_array()
                    .ok_or_else(|| err("INTERNAL_ERROR", "资料列表无效"))?;
                files.extend(rows.iter().cloned());
                if !page["hasMore"].as_bool().unwrap_or(false) {
                    break;
                }
                if rows.is_empty() || files.len() > LIMIT {
                    return Err(err("PROJECT_IMPORT_LIMIT", "来源列表超出范围，请重新预览"));
                }
                query.offset += rows.len();
            }
            (files, snapshot)
        }
    };
    files.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    let mut rows = vec![];
    for f in files {
        let fid = f["id"]
            .as_str()
            .ok_or_else(|| err("INTERNAL_ERROR", "资料标识无效"))?;
        let existing = member(&s.conn, &q.project_id, fid)?;
        rows.push(json!({"id":fid,"name":f["name"],"version":f["version"],"revision":f["revision"],"identity":f["identity"],"existing":existing}));
    }
    let existing = rows.iter().filter(|r| !r["existing"].is_null()).count();
    let fingerprint=format!("{:x}",Sha256::digest(serde_json::to_vec(&json!({"project":p,"source":q.source,"sourceSnapshot":source_snapshot,"files":rows})).map_err(|e|err("INTERNAL_ERROR",e))?));
    Ok(
        json!({"projectId":q.project_id,"expectedVersion":p["version"],"source":q.source,"total":rows.len(),"newCount":rows.len()-existing,"existingCount":existing,"files":rows,"fingerprint":fingerprint,"limit":LIMIT}),
    )
}
impl Store {
    pub fn project_import_preview(&self, v: &Value) -> Result<Value> {
        let q: Request = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let _tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        preview(self, &q)
    }
    pub fn project_import_commit(&self, v: &Value) -> Result<Value> {
        let q: Commit = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )
        .map_err(sql_err)?;
        guard(&tx, &q.project_id, q.expected_version)?;
        let plan = preview(
            self,
            &Request {
                project_id: q.project_id.clone(),
                source: q.source,
            },
        )?;
        if plan["fingerprint"].as_str() != Some(&q.fingerprint) {
            return Err(err(
                "PROJECT_SOURCE_CHANGED",
                "来源或资料已变化，请重新预览后确认",
            ));
        }
        let rows = plan["files"]
            .as_array()
            .ok_or_else(|| err("INVALID_INPUT", "预览无效"))?;
        let time = now();
        let mut added = 0i64;
        for row in rows.iter().filter(|r| r["existing"].is_null()) {
            let fid = row["id"].as_str().unwrap();
            let version = q
                .expected_version
                .checked_add(added + 1)
                .ok_or_else(|| err("VERSION_CONFLICT", "项目版本超出范围"))?;
            tx.execute(
                "INSERT INTO project_files(project_id,file_id,added_at) VALUES(?,?,?)",
                params![q.project_id, fid, time],
            )
            .map_err(sql_err)?;
            tx.execute(
                "UPDATE projects SET version=?,updated_at=max(updated_at,?) WHERE id=?",
                params![version, time, q.project_id],
            )
            .map_err(sql_err)?;
            record(
                &tx,
                &q.project_id,
                version,
                "project.member.put",
                Value::Null,
                member(&tx, &q.project_id, fid)?.unwrap(),
                time,
            )?;
            added += 1;
        }
        let result = json!({"project":project(&tx,&q.project_id)?,"added":added,"skipped":plan["existingCount"],"total":plan["total"]});
        tx.commit().map_err(sql_err)?;
        Ok(result)
    }
}

#[cfg(test)]
#[path = "project_import_tests.rs"]
mod tests;

//! Shared, parameterized structural range for every retrieval branch.
use crate::{
    db::{iv, sv},
    model::*,
};
use rusqlite::types::Value as SqlValue;
use std::{collections::HashSet, path::Path};

pub struct FilterSpec {
    pub sql: String,
    pub args: Vec<SqlValue>,
}
impl FilterSpec {
    pub fn compile(q: &Query) -> Result<Self> {
        let mut sql = " WHERE f.removed_at IS NULL".to_owned();
        let mut args: Vec<SqlValue> = vec![];
        let host = crate::web_reading::host_filter(&q.source_host)?;
        if !host.is_empty() {
            sql.push_str(" AND f.web_source<>'' AND (instr(lower(json_extract(f.web_source,'$.url')),?)=1 OR instr(lower(json_extract(f.web_source,'$.url')),?)=1 OR instr(lower(json_extract(f.web_source,'$.url')),?)=1 OR instr(lower(json_extract(f.web_source,'$.url')),?)=1)");
            for scheme in ["https", "http"] {
                args.push(sv(format!("{scheme}://{host}/")));
                args.push(sv(format!("{scheme}://{host}:")));
            }
        }
        if !q.capture_kind.is_empty() {
            if !["web_page", "web_excerpt", "web_image"].contains(&q.capture_kind.as_str()) {
                return Err(err("INVALID_FILTER", "采集类型无效"));
            }
            sql.push_str(" AND f.web_source<>'' AND json_extract(f.web_source,'$.kind')=?");
            args.push(sv(&q.capture_kind));
        }
        match q.scope.as_str() {
            "inbox" => sql.push_str(" AND (NOT EXISTS(SELECT 1 FROM file_tags WHERE file_id=f.id) OR EXISTS(SELECT 1 FROM file_tags WHERE file_id=f.id AND source='ai' AND COALESCE(json_extract(ai_meta,'$.confirmed'),0)=0))"),
            "recent" => {
                let time = now();
                sql.push_str(" AND f.added>=? AND f.added<=?");
                args.push(iv(time.saturating_sub(7 * 24 * 60 * 60 * 1000)));
                args.push(iv(time));
            }
            "starred" => sql.push_str(" AND f.favorite=1"),
            "unavailable" => sql.push_str(" AND f.status IN ('missing','offline','inaccessible')"),
            _ => {}
        }
        let include: HashSet<_> = q.include.iter().collect();
        if include.iter().any(|t| q.exclude.contains(t)) {
            return Err(err("INVALID_FILTER", "同一标签不能同时包含和排除"));
        }
        if !include.is_empty() {
            sql.push_str(" AND (");
            for (i, tag) in include.iter().enumerate() {
                if i > 0 {
                    sql.push_str(if q.mode == "any" { " OR " } else { " AND " });
                }
                sql.push_str("f.id IN (SELECT file_id FROM file_tags WHERE tag_id=?)");
                args.push(sv((*tag).clone()));
            }
            sql.push(')');
        }
        for tag in &q.exclude {
            sql.push_str(
                " AND NOT EXISTS(SELECT 1 FROM file_tags WHERE file_id=f.id AND tag_id=?)",
            );
            args.push(sv(tag.clone()));
        }
        if !q.kinds.is_empty() {
            sql.push_str(" AND f.kind IN (");
            sql.push_str(&vec!["?"; q.kinds.len()].join(","));
            sql.push(')');
            for kind in &q.kinds {
                args.push(sv(kind.clone()));
            }
        }
        if !q.status.is_empty() {
            sql.push_str(" AND f.status=?");
            args.push(sv(q.status.clone()));
        }
        let date_column = match q.date_basis.as_str() {
            "" | "modified" => "f.modified",
            "added" => "f.added",
            "viewed" => "",
            _ => return Err(err("INVALID_FILTER", "时间依据无效")),
        };
        if !q.date_timezone.is_empty() {
            crate::query_dates::timezone(&q.date_timezone)?;
        }
        if q.date_basis == "viewed" {
            sql.push_str(" AND EXISTS(SELECT 1 FROM memory_events me WHERE me.file_id=f.id AND me.kind='viewed' AND me.occurred_at>=max(0,?-(SELECT retention_days FROM memory_settings WHERE id=1)*86400000)");
            args.push(iv(now()));
            if let Some(from) = q.from {
                sql.push_str(" AND me.occurred_at>=?");
                args.push(iv(from));
            }
            if let Some(to) = q.to {
                sql.push_str(" AND me.occurred_at<?");
                args.push(iv(to));
            }
            sql.push(')');
        } else {
            if let Some(from) = q.from {
                sql.push_str(&format!(" AND {date_column}>=?"));
                args.push(iv(from));
            }
            if let Some(to) = q.to {
                sql.push_str(&format!(" AND {date_column}<?"));
                args.push(iv(to));
            }
        }
        if !q.directory.is_empty() {
            let p = crate::fsops::canonical_display(Path::new(&q.directory))
                .unwrap_or(q.directory.clone());
            if q.recursive {
                let prefix = format!("{}\\", p.trim_end_matches(['\\', '/']));
                sql.push_str(" AND (f.parent=? OR substr(f.parent,1,length(?))=?)");
                args.extend([sv(p), sv(prefix.clone()), sv(prefix)]);
            } else {
                sql.push_str(" AND f.parent=?");
                args.push(sv(p));
            }
        }
        Ok(Self { sql, args })
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;
    #[test]
    fn recent_range_includes_boundary_and_excludes_old_future_removed() {
        let mut q = Query::default();
        q.scope = "recent".into();
        let spec = FilterSpec::compile(&q).unwrap();
        let lower = match spec.args[0] { SqlValue::Integer(n) => n, _ => panic!() };
        let upper = match spec.args[1] { SqlValue::Integer(n) => n, _ => panic!() };
        assert_eq!(upper-lower, 7*24*60*60*1000);
        let conn=rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE files(id TEXT,added INTEGER,removed_at INTEGER);").unwrap();
        for (id,added,removed) in [("boundary",lower,None),("old",lower-1,None),("now",upper,None),("future",upper+1,None),("removed",upper,Some(upper))] {
            conn.execute("INSERT INTO files VALUES(?,?,?)",rusqlite::params![id,added,removed]).unwrap();
        }
        let mut stmt=conn.prepare(&format!("SELECT id FROM files f{} ORDER BY id",spec.sql)).unwrap();
        let ids:Vec<String>=stmt.query_map(rusqlite::params_from_iter(spec.args),|r|r.get(0)).unwrap().map(|r|r.unwrap()).collect();
        assert_eq!(ids,vec!["boundary","now"]);
    }
}

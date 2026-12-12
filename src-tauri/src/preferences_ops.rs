//! Bounded reads and version-protected removal of explicit judgments.
use super::*;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Scope {
    scope: String,
    project_id: Option<String>,
}
impl Scope {
    fn key(&self, conn: &Connection, write: bool) -> Result<String> {
        match (self.scope.as_str(), self.project_id.as_deref()) {
            ("library", None) => Ok("library".into()),
            ("project", Some(p)) if !p.is_empty() && p.len() <= 128 => {
                let state: Option<String> = conn
                    .query_row("SELECT state FROM projects WHERE id=?", [p], |r| r.get(0))
                    .optional()
                    .map_err(sql_err)?;
                match state.as_deref() {
                    Some("active") => {}
                    Some("archived") if !write => {}
                    _ => return Err(err("PREFERENCE_STALE", "项目不存在或已归档")),
                };
                Ok(format!("project:{p}"))
            }
            _ => Err(err("INVALID_INPUT", "必须明确选择反馈范围")),
        }
    }
}
fn scope_version(conn: &Connection, key: &str) -> Result<i64> {
    Ok(conn
        .query_row(
            "SELECT version FROM preference_scopes WHERE id=?",
            [key],
            |r| r.get(0),
        )
        .optional()
        .map_err(sql_err)?
        .unwrap_or(1))
}
fn conflict() -> String {
    err("VERSION_CONFLICT", "偏好或范围已变化，请重新读取")
}
fn increment(v: i64) -> Result<i64> {
    v.checked_add(1).ok_or_else(conflict)
}
fn scene(s: &str) -> Result<String> {
    let s = s.trim();
    if !(1..=64).contains(&s.chars().count()) {
        return Err(err("INVALID_INPUT", "场景长度无效"));
    }
    Ok(s.into())
}
fn dimension(s: &str) -> Result<()> {
    if !["overall", "space", "shelter", "materials", "conditions"].contains(&s) {
        return Err(err("INVALID_INPUT", "评价维度无效"));
    }
    Ok(())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Cursor {
    scope_id: String,
    scope_version: i64,
    scene_filter: Option<String>,
    dimension_filter: Option<String>,
    scene: String,
    dimension: String,
    target_json: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct List {
    scope: String,
    project_id: Option<String>,
    scene: Option<String>,
    dimension: Option<String>,
    #[serde(default = "page_size")]
    limit: i64,
    cursor: Option<Cursor>,
}
fn page_size() -> i64 {
    50
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Clear {
    scope: String,
    project_id: Option<String>,
    scene: String,
    dimension: String,
    target: Target,
    expected_version: i64,
    expected_scope_version: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reset {
    scope: String,
    project_id: Option<String>,
    expected_scope_version: i64,
    expected_preview_token: String,
}

// Stream the exact active reset set; keep memory bounded even for large scopes.
// Length framing prevents field/row concatenation ambiguities.
fn reset_snapshot(conn: &Connection, key: &str, version: i64) -> Result<(i64, String)> {
    let mut digest = Sha256::new();
    let mut feed = |value: &[u8]| {
        digest.update((value.len() as u64).to_le_bytes());
        digest.update(value);
    };
    feed(b"preference-reset-v1");
    let library: String = conn
        .query_row("SELECT value FROM library_meta WHERE key='id'", [], |r| {
            r.get(0)
        })
        .map_err(sql_err)?;
    feed(library.as_bytes());
    feed(key.as_bytes());
    feed(&version.to_le_bytes());
    let mut stmt = conn.prepare("SELECT scene,dimension,target_json,decision,note,version FROM preference_feedback WHERE scope_id=? AND decision IS NOT NULL ORDER BY scene,dimension,target_json").map_err(sql_err)?;
    let mut rows = stmt.query([key]).map_err(sql_err)?;
    let mut count = 0i64;
    while let Some(row) = rows.next().map_err(sql_err)? {
        for column in 0..5 {
            let value: String = row.get(column).map_err(sql_err)?;
            feed(value.as_bytes());
        }
        let revision: i64 = row.get(5).map_err(sql_err)?;
        feed(&revision.to_le_bytes());
        count = count.checked_add(1).ok_or_else(conflict)?;
    }
    Ok((count, format!("{:x}", digest.finalize())))
}

fn source_status(conn: &Connection, target: &Target, scope: &Scope) -> Result<&'static str> {
    let file = conn
        .query_row(
            "SELECT path,revision,identity,status,removed_at FROM files WHERE id=?",
            [target.file_id()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<i64>>(4)?,
                ))
            },
        )
        .optional()
        .map_err(sql_err)?;
    let Some((path, rev, identity, status, removed)) = file else {
        return Ok("missing");
    };
    if removed.is_some() {
        return Ok("missing");
    }
    let (expected_rev, expected_identity) = match target {
        Target::File {
            revision, identity, ..
        } => (revision.as_str(), identity.as_str()),
        Target::ImageReference {
            reference_id,
            reference_version,
            body,
        } => {
            let reference=conn.query_row("SELECT version,state,body_json,file_id,project_id FROM evidence_refs WHERE id=?",[reference_id],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<String>>(3)?,r.get::<_,String>(4)?))).optional().map_err(sql_err)?;
            let Some((version, state, raw, fid, pid)) = reference else {
                return Ok("stale");
            };
            if version != *reference_version
                || state != "active"
                || serde_json::from_str::<Value>(&raw).ok() != serde_json::to_value(body).ok()
                || fid.as_deref() != Some(target.file_id())
                || (scope.scope == "project" && scope.project_id.as_deref() != Some(pid.as_str()))
            {
                return Ok("stale");
            }
            let (_, r, i) = body.source();
            (r, i)
        }
    };
    if rev != expected_rev || identity != expected_identity || status != "available" {
        return Ok("stale");
    }
    if let Some(p) = &scope.project_id {
        let member: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM project_files WHERE project_id=? AND file_id=?)",
                params![p, target.file_id()],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if !member {
            return Ok("stale");
        }
    }
    match crate::fsops::inspect(std::path::Path::new(&path)) {
        Ok(live) if live.revision == expected_rev && live.identity == expected_identity => {
            Ok("current")
        }
        Ok(_) => Ok("stale"),
        Err(_) => Ok(if std::path::Path::new(&path).exists() {
            "unavailable"
        } else {
            "missing"
        }),
    }
}
impl Store {
    pub(crate) fn preferences_list(&self, v: &Value) -> Result<Value> {
        let q: List = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if !(1..=50).contains(&q.limit) {
            return Err(err("INVALID_INPUT", "每页需为 1 至 50 条"));
        }
        let filter = q.scene.as_deref().map(scene).transpose()?;
        if let Some(d) = &q.dimension {
            dimension(d)?;
        }
        let scope = Scope {
            scope: q.scope,
            project_id: q.project_id,
        };
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let key = scope.key(&tx, false)?;
        let sv = scope_version(&tx, &key)?;
        if let Some(c) = &q.cursor {
            if c.scope_id != key
                || c.scope_version != sv
                || c.scene_filter != filter
                || c.dimension_filter != q.dimension
                || c.target_json.len() > 65536
            {
                return Err(conflict());
            }
        }
        let (last_scene, last_dim, last_target) = q
            .cursor
            .as_ref()
            .map(|c| {
                (
                    c.scene.as_str(),
                    c.dimension.as_str(),
                    c.target_json.as_str(),
                )
            })
            .unwrap_or(("", "", ""));
        let mut stmt=tx.prepare("SELECT scene,dimension,target_json,decision,note,version,created_at,updated_at FROM preference_feedback WHERE scope_id=? AND (? IS NULL OR scene=?) AND (? IS NULL OR dimension=?) AND (scene,dimension,target_json)>(?,?,?) ORDER BY scene,dimension,target_json LIMIT ?").map_err(sql_err)?;
        let rows = stmt
            .query_map(
                params![
                    key,
                    filter,
                    filter,
                    q.dimension,
                    q.dimension,
                    last_scene,
                    last_dim,
                    last_target,
                    q.limit + 1
                ],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                    ))
                },
            )
            .map_err(sql_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql_err)?;
        let has_more = rows.len() > q.limit as usize;
        let mut items = Vec::new();
        let mut next = None;
        for (scene, dimension, raw, decision, note, version, created, updated) in
            rows.into_iter().take(q.limit as usize)
        {
            let target: Target =
                serde_json::from_str(&raw).map_err(|e| err("BACKUP_INVALID", e))?;
            let status = source_status(&tx, &target, &scope)?;
            let file_name: Option<String> = tx
                .query_row(
                    "SELECT name FROM files WHERE id=?",
                    [target.file_id()],
                    |r| r.get(0),
                )
                .optional()
                .map_err(sql_err)?;
            if has_more {
                next = Some(Cursor {
                    scope_id: key.clone(),
                    scope_version: sv,
                    scene_filter: filter.clone(),
                    dimension_filter: q.dimension.clone(),
                    scene: scene.clone(),
                    dimension: dimension.clone(),
                    target_json: raw,
                });
            }
            items.push(json!({"scene":scene,"dimension":dimension,"target":target,"decision":decision,"note":note,"version":version,"state":if decision.is_some(){"active"}else{"cleared"},"sourceStatus":status,"fileName":file_name,"createdAt":created,"updatedAt":updated}));
        }
        drop(stmt);
        tx.commit().map_err(sql_err)?;
        Ok(json!({"scopeVersion":sv,"items":items,"nextCursor":next}))
    }
    pub(crate) fn preferences_clear(&mut self, v: &Value) -> Result<Value> {
        let q: Clear = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        q.target.check()?;
        let scene = scene(&q.scene)?;
        dimension(&q.dimension)?;
        if q.expected_version < 1 || q.expected_scope_version < 1 {
            return Err(err("INVALID_INPUT", "预期版本无效"));
        }
        let raw = serde_json::to_string(&q.target).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let key = Scope {
            scope: q.scope,
            project_id: q.project_id,
        }
        .key(&tx, true)?;
        if scope_version(&tx, &key)? != q.expected_scope_version {
            return Err(conflict());
        }
        let version = increment(q.expected_version)?;
        let changed=tx.execute("UPDATE preference_feedback SET decision=NULL,note='',version=?,updated_at=max(updated_at,?) WHERE scope_id=? AND scene=? AND dimension=? AND target_json=? AND version=? AND decision IS NOT NULL",params![version,now(),key,scene,q.dimension,raw,q.expected_version]).map_err(sql_err)?;
        if changed != 1 {
            return Err(conflict());
        }
        tx.commit().map_err(sql_err)?;
        Ok(json!({"version":version,"scopeVersion":q.expected_scope_version}))
    }
    pub(crate) fn preferences_reset_preview(&self, v: &Value) -> Result<Value> {
        let scope: Scope =
            serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let key = scope.key(&tx, false)?;
        let sv = scope_version(&tx, &key)?;
        let (count, token) = reset_snapshot(&tx, &key, sv)?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"scopeVersion":sv,"count":count,"previewToken":token}))
    }
    pub(crate) fn preferences_reset(&mut self, v: &Value) -> Result<Value> {
        let q: Reset = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if q.expected_scope_version < 1
            || q.expected_preview_token.len() != 64
            || !q
                .expected_preview_token
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err(err("INVALID_INPUT", "范围版本无效"));
        }
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        let key = Scope {
            scope: q.scope,
            project_id: q.project_id.clone(),
        }
        .key(&tx, true)?;
        if scope_version(&tx, &key)? != q.expected_scope_version {
            return Err(conflict());
        }
        if reset_snapshot(&tx, &key, q.expected_scope_version)?.1 != q.expected_preview_token {
            return Err(conflict());
        }
        let version = increment(q.expected_scope_version)?;
        tx.execute(
            "INSERT OR IGNORE INTO preference_scopes VALUES(?,?,1)",
            params![key, q.project_id],
        )
        .map_err(sql_err)?;
        let overflow:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM preference_feedback WHERE scope_id=? AND decision IS NOT NULL AND version=9223372036854775807)",[&key],|r|r.get(0)).map_err(sql_err)?;
        if overflow {
            return Err(conflict());
        }
        let count=tx.execute("UPDATE preference_feedback SET decision=NULL,note='',version=version+1,updated_at=max(updated_at,?) WHERE scope_id=? AND decision IS NOT NULL",params![now(),key]).map_err(sql_err)?;
        tx.execute(
            "UPDATE preference_scopes SET version=? WHERE id=?",
            params![version, key],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"scopeVersion":version,"count":count}))
    }
    #[cfg(test)]
    pub(crate) fn preferences_reset_previewed(&mut self, v: &Value) -> Result<Value> {
        let mut scope = json!({"scope":v["scope"]});
        if let Some(project) = v.get("projectId") {
            scope["projectId"] = project.clone();
        }
        let preview = self.preferences_reset_preview(&scope)?;
        let mut request = v.clone();
        request["expectedPreviewToken"] = preview["previewToken"].clone();
        self.preferences_reset(&request)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lookup {
    scope: String,
    project_id: Option<String>,
    scene: String,
    dimension: String,
    target: Target,
}
impl Store {
    pub(crate) fn preferences_get(&self, v: &Value) -> Result<Value> {
        let q: Lookup = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        q.target.check()?;
        let scene = scene(&q.scene)?;
        dimension(&q.dimension)?;
        let tx = self.conn.unchecked_transaction().map_err(sql_err)?;
        let scope = Scope {
            scope: q.scope,
            project_id: q.project_id,
        };
        let key = scope.key(&tx, false)?;
        let sv = scope_version(&tx, &key)?;
        let raw = serde_json::to_string(&q.target).map_err(|e| err("INVALID_INPUT", e))?;
        let feedback:Option<Value>=tx.query_row("SELECT decision,note,version FROM preference_feedback WHERE scope_id=? AND scene=? AND dimension=? AND target_json=?",params![key,scene,q.dimension,raw],|r|Ok(json!({"decision":r.get::<_,Option<String>>(0)?,"note":r.get::<_,String>(1)?,"version":r.get::<_,i64>(2)?}))).optional().map_err(sql_err)?;
        let status = source_status(&tx, &q.target, &scope)?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"scopeVersion":sv,"feedback":feedback,"sourceStatus":status}))
    }
}

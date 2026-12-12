//! Durable, guarded compensation. No SQL is accepted from a log or caller.
use crate::{db::Store, model::*};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct History {
    project_id: String,
    #[serde(default)]
    offset: i64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Undo {
    id: String,
    expected_version: i64,
}
fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T> {
    serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))
}
fn text<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .ok_or_else(|| err("OPERATION_INVALID", "操作快照字段无效"))
}
fn available(conn: &rusqlite::Connection, id: &str) -> Result<bool> {
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM operation_compensations WHERE source_id=? OR compensation_id=?",
            params![id, id],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    Ok(n == 0)
}
impl Store {
    pub fn operations_list(&self, v: &Value) -> Result<Value> {
        let q: History = parse(v)?;
        if q.offset < 0 {
            return Err(err("INVALID_INPUT", "分页无效"));
        }
        let project = crate::projects::project(&self.conn, &q.project_id)?;
        let mut stmt=self.conn.prepare("SELECT id,entity_version,kind,payload_json,created_at FROM operation_log WHERE project_id=? ORDER BY entity_version DESC LIMIT 50 OFFSET ?").map_err(sql_err)?;
        let mut items = vec![];
        for row in stmt
            .query_map(params![q.project_id, q.offset], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .map_err(sql_err)?
        {
            let (id, version, kind, payload, created) = row.map_err(sql_err)?;
            items.push(json!({"id":id,"entityId":q.project_id,"version":version,"kind":kind,"snapshot":serde_json::from_str::<Value>(&payload).map_err(|e|err("OPERATION_INVALID",e))?,"createdAt":created,"canUndo":available(&self.conn,&id)? && project["version"].as_i64()==Some(version)}));
        }
        let mut stmt=self.conn.prepare("SELECT o.id,o.ref_id,o.entity_version,o.before_json,o.after_json,o.created_at,r.version FROM evidence_operations o JOIN evidence_refs r ON r.id=o.ref_id WHERE r.project_id=? ORDER BY o.created_at DESC,o.id LIMIT 50 OFFSET ?").map_err(sql_err)?;
        for row in stmt
            .query_map(params![q.project_id, q.offset], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, i64>(5)?,
                    r.get::<_, i64>(6)?,
                ))
            })
            .map_err(sql_err)?
        {
            let (id, rid, version, b, a, time, current) = row.map_err(sql_err)?;
            items.push(json!({"id":id,"entityId":rid,"version":version,"kind":"evidence.change","snapshot":{"before":serde_json::from_str::<Value>(&b).map_err(|e|err("OPERATION_INVALID",e))?,"after":serde_json::from_str::<Value>(&a).map_err(|e|err("OPERATION_INVALID",e))?},"createdAt":time,"canUndo":available(&self.conn,&id)? && current==version}));
        }
        items.sort_by_key(|v| std::cmp::Reverse(v["createdAt"].as_i64().unwrap_or(0)));
        Ok(json!({"operations":items,"offset":q.offset,"hasMore":items.len()>=50}))
    }
    pub fn operation_undo(&mut self, v: &Value) -> Result<Value> {
        let q: Undo = parse(v)?;
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        if !available(&tx, &q.id)? {
            return Err(err(
                "OPERATION_ALREADY_UNDONE",
                "此操作已撤回或属于补偿记录",
            ));
        }
        let row: Option<(String, i64, String, String)> = tx
            .query_row(
                "SELECT project_id,entity_version,kind,payload_json FROM operation_log WHERE id=?",
                [&q.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(sql_err)?;
        let compensation = if let Some((pid, version, kind, payload)) = row {
            let p = crate::projects::guard(&tx, &pid, q.expected_version)?;
            if version != q.expected_version {
                return Err(err(
                    "VERSION_CONFLICT",
                    "操作后项目已有变化，不能覆盖后续修改",
                ));
            }
            let payload: Value =
                serde_json::from_str(&payload).map_err(|e| err("OPERATION_INVALID", e))?;
            if payload["format"] != 1 {
                return Err(err("OPERATION_INVALID", "操作格式无效"));
            }
            let before = &payload["before"];
            let after = &payload["after"];
            let time = now();
            let (log_kind, b, a) = match kind.as_str() {
                "project.create" | "project.update" => {
                    if *after != p || (!before.is_null() && before["id"] != p["id"]) {
                        return Err(err("VERSION_CONFLICT", "项目快照与当前状态不一致"));
                    }
                    let (name, goal, state) = if kind == "project.create" {
                        (text(&p, "name")?, text(&p, "goal")?, "archived")
                    } else {
                        (
                            text(before, "name")?,
                            text(before, "goal")?,
                            text(before, "state")?,
                        )
                    };
                    if name.trim().is_empty()
                        || name.chars().count() > 120
                        || name.len() > 480
                        || goal.len() > 16384
                        || !["active", "archived"].contains(&state)
                    {
                        return Err(err("OPERATION_INVALID", "项目快照无效"));
                    }
                    tx.execute("UPDATE projects SET name=?,goal=?,state=?,version=version+1,updated_at=max(updated_at,?) WHERE id=?",params![name,goal,state,time,pid]).map_err(sql_err)?;
                    ("project.update", p, crate::projects::project(&tx, &pid)?)
                }
                "project.member.put" | "project.member.remove" => {
                    let row = if after.is_null() { before } else { after };
                    let fid = text(row, "fileId")?;
                    if row["projectId"] != pid
                        || (!before.is_null()
                            && (before["projectId"] != pid || before["fileId"] != fid))
                    {
                        return Err(err("OPERATION_INVALID", "成员快照来源不一致"));
                    }
                    let current = crate::projects::member(&tx, &pid, fid)?.unwrap_or(Value::Null);
                    if current != *after {
                        return Err(err("VERSION_CONFLICT", "成员已变化，不能覆盖后续修改"));
                    }
                    if before.is_null() {
                        tx.execute(
                            "DELETE FROM project_files WHERE project_id=? AND file_id=?",
                            params![pid, fid],
                        )
                        .map_err(sql_err)?;
                    } else {
                        let intent = text(before, "intent")?;
                        let state = text(before, "state")?;
                        let added = before["addedAt"]
                            .as_i64()
                            .filter(|n| *n >= 0)
                            .ok_or_else(|| err("OPERATION_INVALID", "成员时间无效"))?;
                        if intent.len() > 16384
                            || ![
                                "reference",
                                "considering",
                                "adopted",
                                "rejected",
                                "sleeping",
                            ]
                            .contains(&state)
                        {
                            return Err(err("OPERATION_INVALID", "成员快照无效"));
                        }
                        let mv = current["version"]
                            .as_i64()
                            .unwrap_or(before["version"].as_i64().unwrap_or(0));
                        tx.execute("INSERT INTO project_files(project_id,file_id,intent,state,version,added_at) VALUES(?,?,?,?,?,?) ON CONFLICT(project_id,file_id) DO UPDATE SET intent=excluded.intent,state=excluded.state,version=excluded.version,added_at=excluded.added_at",params![pid,fid,intent,state,mv.checked_add(1).ok_or_else(||err("VERSION_CONFLICT","版本溢出"))?,added]).map_err(sql_err)?;
                    }
                    tx.execute("UPDATE projects SET version=version+1,updated_at=max(updated_at,?) WHERE id=?",params![time,pid]).map_err(sql_err)?;
                    let restored = crate::projects::member(&tx, &pid, fid)?.unwrap_or(Value::Null);
                    (
                        if before.is_null() {
                            "project.member.remove"
                        } else {
                            "project.member.put"
                        },
                        current,
                        restored,
                    )
                }
                _ => return Err(err("OPERATION_INVALID", "不支持此操作类型")),
            };
            crate::projects::record(
                &tx,
                &pid,
                q.expected_version
                    .checked_add(1)
                    .ok_or_else(|| err("VERSION_CONFLICT", "版本溢出"))?,
                log_kind,
                b,
                a,
                time,
            )?;
            tx.query_row(
                "SELECT id FROM operation_log WHERE project_id=? AND entity_version=?",
                params![pid, q.expected_version + 1],
                |r| r.get::<_, String>(0),
            )
            .map_err(sql_err)?
        } else {
            let row:Option<(String,i64,String,String)>=tx.query_row("SELECT ref_id,entity_version,before_json,after_json FROM evidence_operations WHERE id=?",[&q.id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).optional().map_err(sql_err)?;
            let (rid, version, before, after) =
                row.ok_or_else(|| err("OPERATION_NOT_FOUND", "操作不存在"))?;
            let current = crate::evidence_refs::snapshot(&tx, &rid)?;
            let after: Value =
                serde_json::from_str(&after).map_err(|e| err("OPERATION_INVALID", e))?;
            if current != after || version != q.expected_version {
                return Err(err("VERSION_CONFLICT", "引用已有后续修改"));
            }
            let before: Value =
                serde_json::from_str(&before).map_err(|e| err("OPERATION_INVALID", e))?;
            let (note, state) = if before.is_null() {
                (text(&current, "note")?, "deleted")
            } else {
                (text(&before, "note")?, text(&before, "state")?)
            };
            if note.len() > 16384 || !["active", "deleted"].contains(&state) {
                return Err(err("OPERATION_INVALID", "引用快照无效"));
            }
            tx.execute(
                "UPDATE evidence_refs SET note=?,state=?,version=version+1,updated_at=? WHERE id=?",
                params![note, state, now(), rid],
            )
            .map_err(sql_err)?;
            let restored = crate::evidence_refs::snapshot(&tx, &rid)?;
            crate::evidence_refs::log(&tx, &rid, current, &restored)?
        };
        tx.execute(
            "INSERT INTO operation_compensations VALUES(?,?,?)",
            params![q.id, compensation, now()],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        Ok(json!({"ok":true,"compensationId":compensation}))
    }
}

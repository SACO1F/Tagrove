use crate::{db::Store, model::*};
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

// Explicit user decisions override the legacy automatic inbox classification.
pub const INBOX_SQL: &str = "COALESCE((SELECT json_extract(value,'$.organized')=0 FROM settings WHERE key='annotation:'||f.id),(NOT EXISTS(SELECT 1 FROM file_tags WHERE file_id=f.id AND COALESCE(json_extract(ai_meta,'$.browserExtensionSource'),0)=0) OR EXISTS(SELECT 1 FROM file_tags WHERE file_id=f.id AND source='ai' AND COALESCE(json_extract(ai_meta,'$.confirmed'),0)=0)))";
pub const ATTENTION_SQL: &str = "(f.status IN ('missing','offline','inaccessible') OR COALESCE((SELECT json_extract(value,'$.attention') FROM settings WHERE key='annotation:'||f.id),0)=1)";
#[derive(Deserialize)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
struct Put { id: String, expected_version: i64, organized: Option<bool>, attention: Option<bool> }
impl Store {
    pub fn annotation_get(&self, id: &str) -> Result<Value> {
        self.file(id)?;
        let raw: Option<String> = self.conn.query_row("SELECT value FROM settings WHERE key=?", [format!("annotation:{id}")], |r|r.get(0)).optional().map_err(sql_err)?;
        let mut value: Value = raw.map(|s|serde_json::from_str(&s).map_err(|e|err("INVALID_STATE",e))).transpose()?.unwrap_or(json!({"version":0,"organized":null,"attention":false}));
        let inbox: bool = self.conn.query_row(&format!("SELECT {INBOX_SQL} FROM files f WHERE id=?"),[id],|r|r.get(0)).map_err(sql_err)?;
        value["effectiveOrganized"]=json!(!inbox);
        Ok(value)
    }
    pub fn annotation_put(&mut self, v: &Value) -> Result<Value> {
        let q: Put=serde_json::from_value(v.clone()).map_err(|e|err("INVALID_INPUT",e))?;
        if q.expected_version<0 || q.expected_version==i64::MAX || (q.organized.is_none() && q.attention.is_none()) { return Err(err("INVALID_INPUT","无效的标注状态")); }
        let tx=self.conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(sql_err)?;
        let available: bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM files WHERE id=? AND removed_at IS NULL)",[&q.id],|r|r.get(0)).map_err(sql_err)?;
        if !available {return Err(err("FILE_NOT_FOUND","文件记录不存在或已移除"));}
        let raw: Option<String>=tx.query_row("SELECT value FROM settings WHERE key=?",[format!("annotation:{}",q.id)],|r|r.get(0)).optional().map_err(sql_err)?;
        let mut state: Value=raw.map(|s|serde_json::from_str(&s).map_err(|e|err("INVALID_STATE",e))).transpose()?.unwrap_or(json!({"version":0,"organized":null,"attention":false}));
        if state["version"]!=json!(q.expected_version) {return Err(err("VERSION_CONFLICT","标注状态已变化，请刷新后重试"));}
        if let Some(value)=q.organized {state["organized"]=json!(value);}
        if let Some(value)=q.attention {state["attention"]=json!(value);}
        state["version"]=json!(q.expected_version+1);
        tx.execute("INSERT INTO settings(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![format!("annotation:{}",q.id),state.to_string()]).map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        self.annotation_get(&q.id)
    }
    pub fn annotation_projects(&self, id: &str) -> Result<Value> {
        self.file(id)?;
        let mut stmt=self.conn.prepare("SELECT p.id,p.name,p.version,p.state,pf.version FROM projects p LEFT JOIN project_files pf ON pf.project_id=p.id AND pf.file_id=? WHERE p.state='active' OR pf.file_id IS NOT NULL ORDER BY p.name,p.id").map_err(sql_err)?;
        let rows=stmt.query_map([id],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"version":r.get::<_,i64>(2)?,"state":r.get::<_,String>(3)?,"memberVersion":r.get::<_,Option<i64>>(4)?}))).map_err(sql_err)?.collect::<std::result::Result<Vec<_>,_>>().map_err(sql_err)?;
        Ok(json!(rows))
    }
}

#[cfg(test)]
mod tests {
 use super::*;
 #[test]
 fn notebook_decisions_persist_guard_versions_and_match_sidebar_counts() {
  let dir=crate::fsops::TmpDir::new();let root=dir.path().join("library");let path=dir.path().join("note.txt");std::fs::write(&path,"test").unwrap();
  let mut store=Store::open(&root).unwrap();store.add_file(&crate::fsops::inspect(&path).unwrap()).unwrap();
  let id:String=store.conn.query_row("SELECT id FROM files",[],|r|r.get(0)).unwrap();
  store.conn.execute("DELETE FROM file_tags WHERE file_id=?",[&id]).unwrap();
  assert_eq!(store.annotation_get(&id).unwrap()["effectiveOrganized"],false);
  store.annotation_put(&json!({"id":id,"expectedVersion":0,"organized":true,"attention":true})).unwrap();
  let mut query=Query::default();query.scope="inbox".into();assert_eq!(store.query(&query).unwrap()["total"],0);query.scope="unavailable".into();assert_eq!(store.query(&query).unwrap()["total"],1);
  let boot=store.bootstrap().unwrap();assert_eq!(boot["counts"]["inbox"],0);assert_eq!(boot["counts"]["unavailable"],1);assert!(boot["settings"].get(format!("annotation:{id}")).is_none());
  assert!(store.annotation_put(&json!({"id":id,"expectedVersion":0,"attention":false})).unwrap_err().starts_with("VERSION_CONFLICT"));
  drop(store);let mut store=Store::open(&root).unwrap();assert_eq!(store.annotation_get(&id).unwrap()["attention"],true);
  store.annotation_put(&json!({"id":id,"expectedVersion":1,"organized":false,"attention":false})).unwrap();
  let boot=store.bootstrap().unwrap();assert_eq!(boot["counts"]["inbox"],1);assert_eq!(boot["counts"]["unavailable"],0);
  store.conn.execute("UPDATE files SET status='missing' WHERE id=?",[&id]).unwrap();assert_eq!(store.bootstrap().unwrap()["counts"]["unavailable"],1);
  let project=store.projects_mutate("projects.create",&json!({"name":"Notebook project","goal":""})).unwrap()["project"].clone();
  store.projects_mutate("projects.members.put",&json!({"projectId":project["id"],"fileId":id,"expectedVersion":project["version"],"expectedMemberVersion":0,"intent":"existing intent","state":"reference"})).unwrap();
  let links=store.annotation_projects(&id).unwrap();assert_eq!(links[0]["memberVersion"],1);assert_eq!(links[0]["version"],2);
  assert!(store.annotation_put(&json!({"id":"absent","expectedVersion":0,"attention":true})).is_err());
 }
}

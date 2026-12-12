//! Versioned image OCR projection. Derived FTS is valid only while its task token is current.
use super::*;
use crate::worker_protocol::Output;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Geometry {
    pub raw_width: u32,
    pub raw_height: u32,
    pub oriented_width: u32,
    pub oriented_height: u32,
    pub input_width: u32,
    pub input_height: u32,
    pub orientation: u8,
}
impl Geometry {
    pub fn check(&self, w: u32, h: u32) -> Result<()> {
        let swapped = matches!(self.orientation, 5..=8);
        let (ow, oh) = if swapped {
            (self.raw_height, self.raw_width)
        } else {
            (self.raw_width, self.raw_height)
        };
        if !(1..=8).contains(&self.orientation)
            || ow != self.oriented_width
            || oh != self.oriented_height
            || w != self.input_width
            || h != self.input_height
            || w == 0
            || h == 0
            || w > 1600
            || h > 1600
            || self.raw_width == 0
            || self.raw_height == 0
            || u64::from(self.raw_width) * u64::from(self.raw_height) > 40_000_000
        {
            return Err(err("OCR_PROTOCOL", "OCR 图像变换不匹配"));
        }
        Ok(())
    }
    pub fn raw_point(&self, x: f64, y: f64) -> (f64, f64) {
        match self.orientation {
            2 => (1.0 - x, y),
            3 => (1.0 - x, 1.0 - y),
            4 => (x, 1.0 - y),
            5 => (y, x),
            6 => (y, 1.0 - x),
            7 => (1.0 - y, 1.0 - x),
            8 => (1.0 - y, x),
            _ => (x, y),
        }
    }
}
pub struct Prepared {
    pub png: String,
    pub geometry: Geometry,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub format: u32,
    pub output: Output,
    pub geometry: Option<Geometry>,
}
// All interpolated aliases below are fixed in production; no user SQL is accepted.
pub const VALID_DOC_SQL:&str="(d.encoding NOT LIKE 'ocr:%' OR EXISTS(SELECT 1 FROM ocrcache.jobs oj JOIN ocrcache.meta om ON om.key='capabilityFingerprint' WHERE oj.file_id=f.id AND oj.revision=f.revision AND oj.identity=f.identity AND oj.state='succeeded' AND d.encoding='ocr:'||om.value||':'||oj.id||':'||oj.generation||':2'))";
pub fn attach(s: &Store) -> Result<()> {
    let _ = database(&s.root)?;
    s.conn
        .execute(
            "ATTACH DATABASE ? AS ocrcache",
            [s.root
                .join("cache/ocr/tasks.sqlite")
                .to_string_lossy()
                .as_ref()],
        )
        .map_err(sql_err)?;
    Ok(())
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Token {
    pub file_id: String,
    pub revision: String,
    pub identity: String,
    pub job_id: String,
    pub generation: i64,
    pub capability: String,
    pub body_hash: String,
    pub line: usize,
}
fn rect(points: &[(f64, f64)]) -> Value {
    let x = points
        .iter()
        .map(|p| p.0)
        .fold(1.0, f64::min)
        .clamp(0.0, 1.0);
    let y = points
        .iter()
        .map(|p| p.1)
        .fold(1.0, f64::min)
        .clamp(0.0, 1.0);
    let right = points.iter().map(|p| p.0).fold(0.0, f64::max).clamp(x, 1.0);
    let bottom = points.iter().map(|p| p.1).fold(0.0, f64::max).clamp(y, 1.0);
    json!({"x":x,"y":y,"width":right-x,"height":bottom-y})
}
pub(super) fn doc(s: &Store, fid: &str) -> Result<Value> {
    let c = database(&s.root)?;
    let (jid, generation, bytes): (String, i64, String) = c
        .query_row(
            "SELECT id,generation,output FROM jobs WHERE file_id=? AND state='succeeded'",
            [fid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(sql_err)?
        .ok_or_else(|| err("OCR_SOURCE", "尚无可用 OCR 结果，请先识别图片"))?;
    let value = super::result(s, &jid)?;
    let geometry: Geometry =
        serde_json::from_value(value["geometry"].clone()).map_err(|e| err("OCR_PROTOCOL", e))?;
    let output: Envelope = serde_json::from_str(&bytes).map_err(|e| err("OCR_PROTOCOL", e))?;
    geometry.check(output.output.width, output.output.height)?;
    let actual_id = super::pdf::source_id(fid).unwrap_or(fid);
    let file = s.file_metadata(actual_id)?;
    let digest = hash(bytes.as_bytes());
    let mut lines = vec![];
    for (i, line) in output.output.lines.iter().enumerate() {
        let oriented: Vec<_> = line
            .points
            .iter()
            .map(|p| {
                (
                    p[0] / geometry.input_width as f64,
                    p[1] / geometry.input_height as f64,
                )
            })
            .collect();
        let raw: Vec<_> = oriented
            .iter()
            .map(|&(x, y)| geometry.raw_point(x, y))
            .collect();
        let token = Token {
            file_id: fid.into(),
            revision: file.revision.clone(),
            identity: file.identity.clone(),
            job_id: jid.clone(),
            generation,
            capability: APPROVED.trim().into(),
            body_hash: digest.clone(),
            line: i,
        };
        lines.push(json!({"text":line.text,"confidence":line.score,"lowConfidence":line.score<0.8,"rect":rect(&oriented),"rawRect":rect(&raw),"token":token}));
    }
    let page = super::pdf::page_number(fid);
    for line in &mut lines {
        if let Some(page) = page {
            line["page"] = json!(page);
        }
    }
    Ok(
        json!({"fileId":actual_id,"page":page,"jobId":jid,"generation":generation,"geometry":geometry,"bodyHash":digest,"capability":APPROVED.trim(),"lines":lines,"empty":lines.is_empty(),"encoding":format!("ocr:{}:{}:{}:2",APPROVED.trim(),jid,generation)}),
    )
}
pub fn document(s: &Store, v: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Q {
        file_id: String,
    }
    let q: Q = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    doc(s, &q.file_id)
}
pub fn resolve(s: &Store, v: &Value) -> Result<Value> {
    let token: Token = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    let d = doc(s, &token.file_id)?;
    let line = d["lines"]
        .get(token.line)
        .ok_or_else(|| err("OCR_SOURCE", "OCR 行已失效"))?;
    let actual: Token =
        serde_json::from_value(line["token"].clone()).map_err(|e| err("OCR_PROTOCOL", e))?;
    if actual != token {
        return Err(err("OCR_SOURCE", "OCR 来源、模型或代次已变化，请重新查找"));
    }
    Ok(line.clone())
}
pub fn snippet(s: &Store, f: &FileRecord, terms: &[String]) -> Result<Option<Value>> {
    let d = match doc(s, &f.id) {
        Ok(d) => d,
        Err(_) => return Ok(None),
    };
    let best = d["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            let key = key(line["text"].as_str().unwrap());
            let n = terms.iter().filter(|t| key.contains(t.as_str())).count();
            (n, line)
        })
        .filter(|(n, _)| *n > 0)
        .max_by_key(|(n, _)| *n);
    Ok(best.map(|(n,line)|json!({"snippet":line["text"],"source":"图片 OCR","encoding":"OCR","coverage":"OCR 派生文字；置信值不是准确率","truncated":false,"ocr":line,"matchedTerms":terms.iter().filter(|t|key(line["text"].as_str().unwrap()).contains(t.as_str())).collect::<Vec<_>>(),"queryTerms":terms.len(),"matchedCount":n,"indexedAt":now()})))
}
pub fn project_pending(s: &Store) -> Result<usize> {
    let invalid=format!("SELECT d.rowid FROM search.docs d LEFT JOIN files f ON f.id=d.id WHERE d.encoding LIKE 'ocr:%' AND (f.id IS NULL OR f.removed_at IS NOT NULL OR f.status!='available' OR f.revision!=d.revision OR f.identity!=d.identity OR NOT {})",VALID_DOC_SQL);
    s.conn
        .execute_batch("SAVEPOINT ocr_cleanup")
        .map_err(sql_err)?;
    let clean = (|| -> Result<()> {
        s.conn
            .execute(
                &format!("DELETE FROM search.body_fts WHERE rowid IN ({invalid})"),
                [],
            )
            .map_err(sql_err)?;
        s.conn
            .execute(
                &format!("DELETE FROM search.docs WHERE rowid IN ({invalid})"),
                [],
            )
            .map_err(sql_err)?;
        Ok(())
    })();
    match clean {
        Ok(()) => s
            .conn
            .execute_batch("RELEASE ocr_cleanup")
            .map_err(sql_err)?,
        Err(e) => {
            let _ = s
                .conn
                .execute_batch("ROLLBACK TO ocr_cleanup;RELEASE ocr_cleanup");
            return Err(e);
        }
    }
    if !s
        .conn
        .query_row(
            "SELECT enabled=1 AND state='active' FROM search.control WHERE id=1",
            [],
            |r| r.get::<_, bool>(0),
        )
        .map_err(sql_err)?
    {
        return Ok(0);
    }
    let mut q=s.conn.prepare("SELECT j.file_id FROM ocrcache.jobs j JOIN ocrcache.meta m ON m.key='capabilityFingerprint' JOIN files f ON f.id=j.file_id LEFT JOIN search.docs d ON d.id=f.id WHERE j.state='succeeded' AND f.kind='image' AND f.removed_at IS NULL AND f.status='available' AND f.revision=j.revision AND f.identity=j.identity AND (d.id IS NULL OR d.state!='done' OR d.encoding!='ocr:'||m.value||':'||j.id||':'||j.generation||':2' OR d.chunk_generation!=(SELECT building FROM search.chunk_control)) ORDER BY j.id LIMIT 5").map_err(sql_err)?;
    let ids = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    drop(q);
    let mut count = 0;
    for fid in ids {
        let d = match doc(s, &fid) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let f = s.file_metadata(&fid)?;
        let body = d["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["text"].as_str().unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        let normalized = key(&body);
        let locations = d["lines"].to_string();
        let bytes = (body.len() + normalized.len() + locations.len()) as i64;
        let tx = s.conn.unchecked_transaction().map_err(sql_err)?;
        let used: i64 = tx
            .query_row(
                "SELECT coalesce(sum(text_bytes),0) FROM search.docs WHERE id!=?",
                [&fid],
                |r| r.get(0),
            )
            .map_err(sql_err)?;
        if used + bytes > 64 * 1024 * 1024 {
            return Err(err("INDEX_FULL", "OCR 正文索引达到容量上限，请清理后重试"));
        }
        let valid:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM ocrcache.jobs WHERE id=? AND generation=? AND state='succeeded')",params![d["jobId"].as_str(),d["generation"].as_i64()],|r|r.get(0)).map_err(sql_err)?;
        if !valid {
            continue;
        }
        tx.execute("INSERT INTO search.docs(id,path,revision,identity,parser,state) VALUES(?,?,?,?,3,'done') ON CONFLICT(id) DO NOTHING",params![fid,f.path,f.revision,f.identity]).map_err(sql_err)?;
        let rowid: i64 = tx
            .query_row("SELECT rowid FROM search.docs WHERE id=?", [&fid], |r| {
                r.get(0)
            })
            .map_err(sql_err)?;
        tx.execute("DELETE FROM search.body_fts WHERE rowid=?", [rowid])
            .map_err(sql_err)?;
        tx.execute("UPDATE search.docs SET path=?,revision=?,identity=?,parser=3,state='done',body=?,body_key=?,text_bytes=?,encoding=?,locations=?,coverage='图片 OCR 派生文字',truncated=0,error='',updated_at=?,chunk_generation=(SELECT building FROM search.chunk_control) WHERE id=?",params![f.path,f.revision,f.identity,body,normalized,bytes,d["encoding"].as_str(),locations,now(),fid]).map_err(sql_err)?;
        tx.execute(
            "INSERT INTO search.body_fts(rowid,body_key) VALUES(?,?)",
            params![rowid, normalized],
        )
        .map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        count += 1;
    }
    Ok(count + super::pdf::project(s)?)
}
#[cfg(test)]
#[path = "ocr_text_tests.rs"]
mod tests;

//! Selected-page raster input from the local PDF.js reader. No document-wide OCR.
use super::*;
use base64::Engine;

pub(super) fn schema(c: &Connection) -> Result<()> {
    c.execute_batch("CREATE TABLE IF NOT EXISTS pdf_pages(job_file_id TEXT PRIMARY KEY,file_id TEXT NOT NULL,page INTEGER NOT NULL,rotation INTEGER NOT NULL,width INTEGER NOT NULL,height INTEGER NOT NULL,png TEXT NOT NULL,body_key TEXT NOT NULL DEFAULT '',projected TEXT NOT NULL DEFAULT '');CREATE INDEX IF NOT EXISTS pdf_source ON pdf_pages(file_id,page);").map_err(sql_err)
}
pub(super) fn source_id(fid: &str) -> Option<&str> {
    fid.strip_prefix("@pdf:")?.split_once(':').map(|(_, id)| id)
}
pub(super) fn page_number(fid: &str) -> Option<u32> {
    fid.strip_prefix("@pdf:")?.split_once(':')?.0.parse().ok()
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Input {
    file_id: String,
    revision: String,
    identity: String,
    page: u32,
    rotation: u32,
    width: u32,
    height: u32,
    png: String,
    native_text: String,
}
fn source(s: &Store, fid: &str, revision: &str, identity: &str) -> Result<FileRecord> {
    let f = s.file_metadata(fid)?;
    let j = Job {
        id: String::new(),
        fid: fid.into(),
        revision: revision.into(),
        identity: identity.into(),
        generation: 0,
    };
    if f.kind != "pdf" || !source_current(s, &j) {
        return Err(err("OCR_SOURCE", "PDF 来源已变化，请刷新后重试"));
    }
    Ok(f)
}
fn valid_text(value: &str) -> bool {
    let chars: Vec<_> = value.chars().filter(|c| !c.is_whitespace()).collect();
    chars.iter().filter(|c| c.is_alphanumeric()).count() >= 8
        && chars
            .iter()
            .filter(|c| c.is_control() || **c == '\u{fffd}')
            .count()
            * 10
            < chars.len().max(1)
}
pub fn enqueue(s: &Store, v: &Value) -> Result<Value> {
    if !super::allowed(&s.root)? {return Err(err("OCR_DISABLED","请先开启离线 OCR"));}
    let q: Input = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    let f = source(s, &q.file_id, &q.revision, &q.identity)?;
    if q.page == 0
        || q.page > 500
        || ![0, 90, 180, 270].contains(&q.rotation)
        || q.native_text.len() > 256 * 1024
    {
        return Err(err(
            "OCR_LIMIT",
            "PDF 仅处理选定的前 500 页，文字层或旋转信息超限",
        ));
    }
    // PDF.js supplies the same page text used by the reader's selectable layer.
    // This is a trusted local-renderer report, not independent raster attestation.
    let native = crate::pdf_index::ocr_page(&f, q.page)?;
    source(s, &q.file_id, &q.revision, &q.identity)?;
    if valid_text(&q.native_text) || valid_text(&native) {
        return Ok(json!({"skipped":true,"page":q.page,"reason":"native-text"}));
    }
    if !cap_path(&s.root).join("manifest.json").is_file() {
        return Err(err("OCR_NOT_INSTALLED", "请先安装匹配的离线 OCR 能力包"));
    }
    if q.width == 0
        || q.height == 0
        || q.width > 1600
        || q.height > 1600
        || q.png.len() > 12 * 1024 * 1024
    {
        return Err(err("OCR_LIMIT", "PDF 页位图超过 1600 像素或 8 MiB 上限"));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(&q.png)
        .map_err(|e| err("OCR_SOURCE", e))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(err("OCR_LIMIT", "PDF 页位图超过 8 MiB"));
    }
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let dimensions = reader.into_dimensions().map_err(|e| err("OCR_SOURCE", e))?;
    if dimensions != (q.width, q.height) {
        return Err(err("OCR_SOURCE", "PDF 页位图尺寸不匹配"));
    }
    let c = database(&s.root)?;
    let tx = c.unchecked_transaction().map_err(sql_err)?;
    let fid = format!("@pdf:{}:{}", q.page, q.file_id);
    let existing: Option<(String, String, String, String)> = tx
        .query_row(
            "SELECT id,state,revision,identity FROM jobs WHERE file_id=?",
            [&fid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(sql_err)?;
    if let Some((jid, state, rev, ident)) = &existing {
        if ["queued", "running", "succeeded"].contains(&state.as_str())
            && rev == &q.revision
            && ident == &q.identity
        {
            return Ok(json!({"ids":[jid],"page":q.page,"cached":true}));
        }
    }
    let count: i64 = tx
        .query_row("SELECT count(*) FROM jobs", [], |r| r.get(0))
        .map_err(sql_err)?;
    let used: i64 = tx
        .query_row(
            "SELECT coalesce(sum(length(png)),0) FROM pdf_pages WHERE job_file_id!=?",
            [&fid],
            |r| r.get(0),
        )
        .map_err(sql_err)?;
    if count >= 5000 || used + q.png.len() as i64 > 128 * 1024 * 1024 {
        return Err(err(
            "OCR_LIMIT",
            "PDF 页缓存已满，请在偏好设置清理 OCR 后重试",
        ));
    }
    let jid = existing.map(|x| x.0).unwrap_or_else(id);
    let generation = token(&tx)?;
    tx.execute("INSERT INTO pdf_pages(job_file_id,file_id,page,rotation,width,height,png) VALUES(?,?,?,?,?,?,?) ON CONFLICT(job_file_id) DO UPDATE SET rotation=excluded.rotation,width=excluded.width,height=excluded.height,png=excluded.png,body_key='',projected=''",params![fid,q.file_id,q.page,q.rotation,q.width,q.height,q.png]).map_err(sql_err)?;
    tx.execute("INSERT INTO jobs(id,file_id,revision,identity,generation,state,created,updated) VALUES(?,?,?,?,?,'queued',?,?) ON CONFLICT(file_id) DO UPDATE SET revision=excluded.revision,identity=excluded.identity,generation=excluded.generation,state='queued',error='',output='',updated=excluded.updated",params![jid,fid,q.revision,q.identity,generation,now(),now()]).map_err(sql_err)?;
    tx.execute("UPDATE control SET enabled=1", [])
        .map_err(sql_err)?;
    tx.commit().map_err(sql_err)?;
    Ok(json!({"ids":[jid],"page":q.page,"cached":false}))
}
pub(super) fn image(s: &Store, j: &Job) -> Result<text::Prepared> {
    let c = database(&s.root)?;
    let (png, w, h): (String, u32, u32) = c
        .query_row(
            "SELECT png,width,height FROM pdf_pages WHERE job_file_id=?",
            [&j.fid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(sql_err)?;
    let geometry = text::Geometry {
        raw_width: w,
        raw_height: h,
        oriented_width: w,
        oriented_height: h,
        input_width: w,
        input_height: h,
        orientation: 1,
    };
    geometry.check(w, h)?;
    Ok(text::Prepared { png, geometry })
}
pub(super) fn resume(s: &Store, fid: &str) -> Result<Value> {
    let c = database(&s.root)?;
    let j = c
        .query_row(
            "SELECT id,file_id,revision,identity,generation FROM jobs WHERE file_id=?",
            [fid],
            |r| {
                Ok(Job {
                    id: r.get(0)?,
                    fid: r.get(1)?,
                    revision: r.get(2)?,
                    identity: r.get(3)?,
                    generation: r.get(4)?,
                })
            },
        )
        .map_err(sql_err)?;
    if !source_current(s, &j) {
        return Err(err("OCR_SOURCE", "PDF 来源已变化，请重新打开页面识别"));
    }
    let generation = token(&c)?;
    c.execute(
        "UPDATE jobs SET state='queued',output='',error='',generation=?,updated=? WHERE id=?",
        params![generation, now(), j.id],
    )
    .map_err(sql_err)?;
    c.execute("UPDATE control SET enabled=1", [])
        .map_err(sql_err)?;
    Ok(json!({"ids":[j.id]}))
}
pub fn document(s: &Store, v: &Value) -> Result<Value> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Q {
        file_id: String,
        page: u32,
    }
    let q: Q = serde_json::from_value(v.clone()).map_err(|e| err("INVALID_INPUT", e))?;
    text::doc(s, &format!("@pdf:{}:{}", q.page, q.file_id))
}
pub(super) fn project(s: &Store) -> Result<usize> {
    let mut q=s.conn.prepare("SELECT p.job_file_id FROM ocrcache.pdf_pages p JOIN ocrcache.jobs j ON j.file_id=p.job_file_id JOIN files f ON f.id=p.file_id WHERE j.state='succeeded' AND j.revision=f.revision AND j.identity=f.identity AND f.removed_at IS NULL AND f.status='available' AND p.projected!=j.id||':'||j.generation LIMIT 5").map_err(sql_err)?;
    let ids = q
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    drop(q);
    let mut n = 0;
    for fid in ids {
        let d = match text::doc(s, &fid) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let body = d["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["text"].as_str().unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        s.conn
            .execute(
                "UPDATE ocrcache.pdf_pages SET body_key=?,projected=? WHERE job_file_id=?",
                params![
                    key(&body),
                    format!("{}:{}", d["jobId"].as_str().unwrap(), d["generation"]),
                    fid
                ],
            )
            .map_err(sql_err)?;
        n += 1;
    }
    Ok(n)
}
pub const CURRENT_SQL: &str="j.state='succeeded' AND j.revision=f.revision AND j.identity=f.identity AND p.projected=j.id||':'||j.generation";
pub fn snippet(s: &Store, f: &FileRecord, terms: &[String]) -> Result<Option<Value>> {
    let mut q=s.conn.prepare(&format!("SELECT p.job_file_id FROM ocrcache.pdf_pages p JOIN ocrcache.jobs j ON j.file_id=p.job_file_id JOIN files f ON f.id=p.file_id WHERE p.file_id=? AND {} ORDER BY p.page",CURRENT_SQL)).map_err(sql_err)?;
    let ids = q
        .query_map([&f.id], |r| r.get::<_, String>(0))
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    let mut best: Option<(usize, Value)> = None;
    for fid in ids {
        let d = match text::doc(s, &fid) {
            Ok(d) => d,
            Err(_) => continue,
        };
        for line in d["lines"].as_array().unwrap() {
            let normalized = key(line["text"].as_str().unwrap());
            let matched: Vec<_> = terms
                .iter()
                .filter(|t| normalized.contains(t.as_str()))
                .collect();
            if matched.is_empty() || best.as_ref().is_some_and(|(n, _)| *n >= matched.len()) {
                continue;
            }
            best = Some((
                matched.len(),
                json!({"snippet":line["text"],"source":"PDF OCR","encoding":"OCR","coverage":"选定页 OCR 派生文字；置信值不是准确率","truncated":false,"ocr":line,"location":{"kind":"pdf","page":d["page"]},"matchedTerms":matched,"queryTerms":terms.len(),"indexedAt":now()}),
            ));
        }
    }
    Ok(best.map(|(_, v)| v))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (fsops::TmpDir, Store, FileRecord, Value) {
        let d = fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let path = d.path().join("mixed.pdf");
        fs::write(
            &path,
            crate::pdf_index::fixture(&["Native TEXTONLY42 page", "", ""]),
        )
        .unwrap();
        s.add_file_with_ai(&fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let fid: String = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let f = s.file(&fid).unwrap();
        fs::create_dir_all(cap_path(&s.root)).unwrap();
        fs::write(cap_path(&s.root).join("manifest.json"), b"test-only").unwrap();
        let mut png = std::io::Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(200, 100)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let input = json!({"fileId":fid,"revision":f.revision,"identity":f.identity,"page":2,"rotation":0,"width":200,"height":100,"png":base64::engine::general_purpose::STANDARD.encode(png.into_inner()),"nativeText":""});
        s.search_control("enable").unwrap();
        (d, s, f, input)
    }
    fn finish(s: &Store, jid: &str, word: &str) {
        let generation: i64 = s
            .conn
            .query_row(
                "SELECT generation FROM ocrcache.jobs WHERE id=?",
                [jid],
                |r| r.get(0),
            )
            .unwrap();
        let prepared = image(
            s,
            &Job {
                id: jid.into(),
                fid: s
                    .conn
                    .query_row("SELECT file_id FROM ocrcache.jobs WHERE id=?", [jid], |r| {
                        r.get(0)
                    })
                    .unwrap(),
                revision: String::new(),
                identity: String::new(),
                generation,
            },
        )
        .unwrap();
        let output = worker_protocol::Output {
            kind: "recognized".into(),
            engine: "RapidOCR".into(),
            engine_version: "3.10.0".into(),
            runtime_version: "1.31.0".into(),
            width: 200,
            height: 100,
            lines: vec![worker_protocol::Line {
                text: word.into(),
                score: 0.97,
                points: [[20., 10.], [180., 10.], [180., 70.], [20., 70.]],
            }],
        };
        let bytes = serde_json::to_string(&text::Envelope {
            format: 2,
            output,
            geometry: Some(prepared.geometry),
        })
        .unwrap();
        s.conn
            .execute(
                "UPDATE ocrcache.jobs SET state='succeeded',output=? WHERE id=?",
                params![bytes, jid],
            )
            .unwrap();
        project_pending(s).unwrap();
    }
    #[test]
    fn native_page_skip_and_strict_page_input() {
        let (_d, s, _f, mut input) = fixture();
        input["page"] = json!(1);
        assert_eq!(enqueue(&s, &input).unwrap()["skipped"], true);
        assert_eq!(status(&s.root).unwrap()["total"], 0);
        for page in [0, 4, 501] {
            input["page"] = json!(page);
            assert!(enqueue(&s, &input).is_err());
        }
        input["page"] = json!(2);
        input["width"] = json!(1601);
        assert!(enqueue(&s, &input).is_err());
        input["width"] = json!(199);
        assert!(enqueue(&s, &input).is_err());
        input["width"] = json!(200);
        input["path"] = json!("forged");
        assert!(enqueue(&s, &input).is_err());
    }
    #[test]
    fn pages_search_resolve_rebuild_clear_and_stale_source() {
        let (_d, s, f, mut input) = fixture();
        let first = enqueue(&s, &input).unwrap()["ids"][0]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(enqueue(&s, &input).unwrap()["ids"][0], first);
        finish(&s, &first, "SCANPAGE42");
        input["page"] = json!(3);
        input["rotation"] = json!(90);
        let second = enqueue(&s, &input).unwrap()["ids"][0]
            .as_str()
            .unwrap()
            .to_string();
        finish(&s, &second, "ROTATEDPAGE42");
        for (word, page) in [("SCANPAGE42", 2), ("ROTATEDPAGE42", 3)] {
            let query = Query {
                text: word.into(),
                search_mode: "content".into(),
                ..Default::default()
            };
            let hits = s.query(&query).unwrap();
            assert_eq!(hits["total"], 1);
            let line = &hits["files"][0]["contentMatch"]["ocr"];
            assert_eq!(line["page"], page);
            assert_eq!(line["rect"]["x"], 0.1);
            assert_eq!(resolve(&s, &line["token"]).unwrap()["text"], word);
            let mut forged = line["token"].clone();
            forged["fileId"] = json!(format!("@pdf:1:{}", f.id));
            assert!(resolve(&s, &forged).is_err());
        }
        s.search_control("rebuild").unwrap();
        project_pending(&s).unwrap();
        let token =
            document(&s, &json!({"fileId":f.id,"page":2})).unwrap()["lines"][0]["token"].clone();
        fs::write(&f.path, crate::pdf_index::fixture(&["changed"])).unwrap();
        assert!(resolve(&s, &token).is_err());
        assert!(resume(&s, &format!("@pdf:2:{}", f.id)).is_err());
        control(&s.root, "clear", None).unwrap();
        assert_eq!(
            s.conn
                .query_row("SELECT count(*) FROM ocrcache.pdf_pages", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn text_layer_gate() {
        assert!(valid_text("已有有效文字层，跳过重复识别"));
        assert!(valid_text("Native text page 42"));
        assert!(!valid_text("1"));
        assert!(!valid_text("\u{fffd}"));
        assert!(!valid_text(""));
    }
    #[test]
    fn page_identity() {
        assert_eq!(source_id("@pdf:37:abc-def"), Some("abc-def"));
        assert_eq!(page_number("@pdf:37:abc-def"), Some(37));
        assert_eq!(source_id("image-id"), None);
    }
}

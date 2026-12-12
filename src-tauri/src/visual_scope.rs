//! V02 scope boundary: reuse validated query preparation and the shared FilterSpec.
//! Returned scope is a snapshot, not an authorization token for later writes.
use crate::{db::Store, filter_spec::FilterSpec, model::*, retrieval};
use rusqlite::params_from_iter;
use serde_json::{json, Value};
pub fn prepare(s: &Store, v: &Value) -> Result<Value> {
    let request = retrieval::Request::parse(v)?;
    let q = request.prepare(s)?;
    let filter = FilterSpec::compile(&q)?;
    let sql=format!("SELECT f.id,f.revision,f.identity,f.path FROM files f {} AND f.kind='image' AND f.status='available' ORDER BY f.id LIMIT 10001",filter.sql);
    let mut stmt = s.conn.prepare(&sql).map_err(sql_err)?;
    let rows = stmt
        .query_map(params_from_iter(filter.args.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(sql_err)?
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(sql_err)?;
    if rows.len() > 10000 {
        return Err(err("SEARCH_LIMIT", "视觉候选超过 10000 份，请缩小范围"));
    }
    let mut files = vec![];
    let mut stale = 0;
    for (id, revision, identity, path) in rows {
        if crate::fsops::inspect(std::path::Path::new(&path))
            .is_ok_and(|f| f.revision == revision && f.identity == identity)
        {
            files.push(json!({"fileId":id,"revision":revision,"identity":identity}));
        } else {
            stale += 1;
        }
    }
    Ok(
        json!({"queryFingerprint":retrieval::fingerprint(&q),"dataStamp":retrieval::data_stamp(s)?,"files":files,"skippedStale":stale,"snapshotOnly":true,"desktopSearchIntegrated":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (crate::fsops::TmpDir, Store, String) {
        let d = crate::fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let p = d.path().join("image.png");
        image::RgbImage::new(20, 20).save(&p).unwrap();
        s.add_file(&crate::fsops::inspect(&p).unwrap()).unwrap();
        let id = s
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        (d, s, id)
    }
    fn query(q: Value) -> Value {
        json!({"query":q,"retrieval":"local","ranking":"rrf"})
    }
    #[test]
    fn validated_shared_kind_and_favorite_scope() {
        let (_d, s, id) = fixture();
        let all = prepare(&s, &query(json!({}))).unwrap();
        assert_eq!(all["files"][0]["fileId"], id);
        assert_eq!(
            prepare(&s, &query(json!({"kinds":["pdf"]}))).unwrap()["files"],
            json!([])
        );
        assert_eq!(
            prepare(&s, &query(json!({"scope":"starred"}))).unwrap()["files"],
            json!([])
        );
        assert!(prepare(&s, &query(json!({"path":"untrusted"}))).is_err());
    }
    #[test]
    fn physical_change_and_removed_source_are_excluded() {
        let (d, s, id) = fixture();
        std::fs::write(d.path().join("image.png"), b"changed").unwrap();
        let result = prepare(&s, &query(json!({}))).unwrap();
        assert_eq!(result["files"], json!([]));
        assert_eq!(result["skippedStale"], 1);
        s.conn
            .execute("UPDATE files SET removed_at=1 WHERE id=?", [id])
            .unwrap();
        assert_eq!(prepare(&s, &query(json!({}))).unwrap()["skippedStale"], 0);
    }
    #[test]
    fn text_and_paging_do_not_narrow_visual_scope() {
        let (_d, s, _) = fixture();
        let a = prepare(&s, &query(json!({}))).unwrap();
        let b = prepare(
            &s,
            &query(json!({"text":"unmatched visual description","offset":100,"limit":1})),
        )
        .unwrap();
        assert_eq!(a["files"], b["files"]);
        assert_ne!(a["queryFingerprint"], b["queryFingerprint"]);
    }
}

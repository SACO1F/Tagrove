//! Bounded on-demand source/hash validation; never launches inference.
use crate::{db::Store, model::*, visual_index, visual_scope};
use serde_json::{json, Value};
pub fn inspect(s: &Store, v: &Value) -> Result<Value> {
    let scope = visual_scope::prepare(s, v)?;
    let files = scope["files"].as_array().unwrap();
    if files.len() > 50 {
        return Err(err("VISUAL_LIMIT", "覆盖核验每次最多 50 份，请缩小范围"));
    }
    let (mut ready, mut pending, mut errors) = (0, 0, 0);
    for f in files {
        match visual_index::prepare(s, f["fileId"].as_str().unwrap()) {
            Ok(p) if p.cached => ready += 1,
            Ok(_) => pending += 1,
            Err(_) => errors += 1,
        }
    }
    Ok(
        json!({"eligible":files.len(),"ready":ready,"pending":pending,"sourceErrors":errors,"skippedStale":scope["skippedStale"],"queryFingerprint":scope["queryFingerprint"],"snapshotOnly":true,"inferenceStarted":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_and_scoped_missing_cache() {
        let d = crate::fsops::TmpDir::new();
        let mut s = Store::open(&d.path().join("library")).unwrap();
        let q = json!({"query":{},"retrieval":"local","ranking":"rrf"});
        assert_eq!(inspect(&s, &q).unwrap()["eligible"], 0);
        let p = d.path().join("coverage.png");
        image::RgbImage::new(10, 10).save(&p).unwrap();
        s.add_file(&crate::fsops::inspect(&p).unwrap()).unwrap();
        let result = inspect(&s, &q).unwrap();
        assert_eq!(result["pending"], 1);
        assert_eq!(result["ready"], 0);
        let excluded = json!({"query":{"kinds":["pdf"]},"retrieval":"local","ranking":"rrf"});
        assert_eq!(inspect(&s, &excluded).unwrap()["eligible"], 0);
    }
}

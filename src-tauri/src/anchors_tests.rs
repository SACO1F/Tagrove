use super::*;
use crate::{fsops, search};
use std::fs;
fn document(body: &str, locations: Vec<Value>) -> Document {
    Document {
        body: body.into(),
        normalized: key(body),
        locations,
        source: Source {
            file_id: "fixture".into(),
            revision: "r1".into(),
            identity: "i1".into(),
            parser: search::PARSER,
            projection: "extractedText".into(),
            body_hash: format!("{:x}", Sha256::digest(body.as_bytes())),
        },
    }
}
struct F {
    d: fsops::TmpDir,
    s: Store,
}
impl F {
    fn new() -> Self {
        let d = fsops::TmpDir::new();
        let s = Store::open(&d.path().join("library")).unwrap();
        s.search_control("enable").unwrap();
        Self { d, s }
    }
    fn add(&mut self, name: &str, body: &[u8]) -> FileRecord {
        let p = self.d.path().join(name);
        fs::write(&p, body).unwrap();
        self.s.add_file(&fsops::inspect(&p).unwrap()).unwrap();
        while let Some(w) = self.s.search_next().unwrap() {
            self.s.search_commit(&w, search::read(&w)).unwrap();
        }
        let id: String = self
            .s
            .conn
            .query_row("SELECT id FROM files WHERE name=?", [name], |r| r.get(0))
            .unwrap();
        self.s.file_metadata(&id).unwrap()
    }
}

#[test]
fn scalar_utf16_roundtrips_and_rejects_half_surrogates() {
    let text = "中😀e\u{301}ß尾";
    let offsets = [0, 1, 3, 4, 5, 6, 7];
    for (scalar, utf16) in offsets.into_iter().enumerate() {
        assert_eq!(scalar_to_utf16(text, scalar).unwrap(), utf16);
        assert_eq!(utf16_to_scalar(text, utf16).unwrap(), scalar);
    }
    assert!(utf16_to_scalar(text, 2).is_err());
    assert!(scalar_to_utf16(text, 7).is_err());
    assert_eq!(
        to_utf16(text, Range { start: 2, end: 4 }).unwrap(),
        Range { start: 3, end: 5 }
    );
    assert_eq!(
        from_utf16(text, Range { start: 1, end: 3 }).unwrap(),
        Range { start: 1, end: 2 }
    );
    assert!(from_utf16(text, Range { start: 2, end: 3 }).is_err());
    assert!(slice(text, Range { start: 4, end: 2 }).is_err());
    assert_eq!(
        to_utf16("", Range { start: 0, end: 0 }).unwrap(),
        Range { start: 0, end: 0 }
    );
}

#[test]
fn normalization_expansion_composition_reordering_and_emoji_are_mapped() {
    let cases = [
        (
            "中😀e\u{301}ß尾",
            "中😀éss尾",
            Range { start: 3, end: 5 },
            Range { start: 4, end: 5 },
        ),
        (
            "中😀e\u{301}ß尾",
            "中😀éss尾",
            Range { start: 2, end: 3 },
            Range { start: 2, end: 4 },
        ),
        (
            "a\u{315}\u{300}X",
            "à\u{315}x",
            Range { start: 0, end: 1 },
            Range { start: 0, end: 3 },
        ),
        (
            "\u{1100}\u{1161}尾",
            "가尾",
            Range { start: 0, end: 1 },
            Range { start: 0, end: 2 },
        ),
        (
            "👩‍👩‍👧‍👦尾",
            "👩‍👩‍👧‍👦尾",
            Range { start: 2, end: 3 },
            Range { start: 2, end: 3 },
        ),
        (
            "A\r\nB",
            "a\r\nb",
            Range { start: 2, end: 3 },
            Range { start: 2, end: 3 },
        ),
    ];
    for (body, normalized, range, expected) in cases {
        assert_eq!(key(body), normalized);
        assert_eq!(
            normalized_ranges(body, normalized, &[range]).unwrap(),
            vec![expected]
        );
    }
    assert!(normalized_ranges("text", "corrupt", &[Range { start: 0, end: 1 }]).is_err());
    assert!(normalized_ranges("text", "text", &[Range { start: 0, end: 0 }]).is_err());
    assert!(normalized_ranges("text", "text", &[Range { start: 0, end: 99 }]).is_err());
}

#[test]
fn legacy_pdf_word_and_sheet_coordinates_remain_explicit() {
    let cases = [
        json!({"kind":"pdf","page":2,"start":1,"length":2}),
        json!({"kind":"word","block":0,"paragraph":1,"start":1,"length":2}),
        json!({"kind":"word","block":1,"tableRow":0,"tableColumn":0,"cellParagraph":0,"start":1,"length":2}),
        json!({"kind":"sheet","sheet":0,"sheetName":"数据","row":2,"column":27,"cell":"AB2","start":1,"length":2}),
    ];
    for location in cases {
        assert_eq!(
            legacy_range(&location, 2).unwrap(),
            Range { start: 0, end: 2 }
        );
        Target::from_legacy(&location).unwrap().validate().unwrap();
    }
    for location in [
        json!({"kind":"pdf","page":0}),
        json!({"kind":"sheet","sheet":0,"sheetName":"数据","row":2,"column":1,"cell":"A2"}),
        json!({"kind":"word","block":0,"tableRow":0}),
    ] {
        assert!(Target::from_legacy(&location).is_err());
    }
    assert!(legacy_range(&json!({"start":0,"length":1}), 10).is_err());
    assert!(legacy_range(&json!({"start":2,"length":usize::MAX}), 10).is_err());
}

#[test]
fn anchor_validates_quote_source_target_version_and_structure_boundaries() {
    let doc = document(
        "页一\n页二",
        vec![
            json!({"kind":"pdf","page":1,"start":1,"length":2}),
            json!({"kind":"pdf","page":2,"start":4,"length":2}),
        ],
    );
    let anchor = doc.anchor(Range { start: 3, end: 5 }, None).unwrap();
    assert_eq!(anchor.quote, "页二");
    assert_eq!(anchor.target, Target::Pdf { page: 2 });
    doc.validate(&anchor).unwrap();
    for field in ["quote", "source", "target", "version", "range", "unitRange"] {
        let mut v = json!(anchor);
        match field {
            "quote" => v[field] = json!("别处"),
            "source" => v[field]["revision"] = json!("new"),
            "target" => v[field]["page"] = json!(1),
            "version" => v[field] = json!(2),
            "range" => v[field]["start"] = json!(0),
            _ => v[field]["start"] = json!(0),
        }
        let a: Anchor = serde_json::from_value(v).unwrap();
        assert!(doc.validate(&a).is_err(), "{field}");
    }
    assert!(doc.anchor(Range { start: 1, end: 4 }, None).is_err());
    let mut v = json!(anchor);
    v["externalCandidates"] = json!(["x"]);
    assert!(serde_json::from_value::<Anchor>(v).is_err());
}

#[test]
fn local_search_uses_original_offsets_after_normalization_changes() {
    let mut f = F::new();
    for (name, body, expected) in [
        ("expansion.txt", format!("{}目标", "ß".repeat(60)), 60),
        (
            "composition.txt",
            format!("{}目标", "e\u{301}".repeat(80)),
            160,
        ),
    ] {
        let file = f.add(name, body.as_bytes());
        let value =
            f.s.search_snippet(&file, &["目标".into()])
                .unwrap()
                .unwrap();
        let anchor: Anchor = serde_json::from_value(value["anchor"].clone()).unwrap();
        assert_eq!(
            anchor.range,
            Range {
                start: expected,
                end: expected + 2
            }
        );
        assert_eq!(anchor.quote, "目标");
        assert!(value["snippet"].as_str().unwrap().contains("目标"));
        assert_eq!(value["characterOffset"], expected - 35);
        f.s.anchor_document(&file)
            .unwrap()
            .validate(&anchor)
            .unwrap();
    }
}

#[test]
fn csv_multiline_unicode_cells_emit_verified_cell_anchors() {
    let mut f = F::new();
    let file = f.add(
        "cells.csv",
        "标题,备注\r\n入口,\"😀e\u{301}Straße\n目标\"\r\n".as_bytes(),
    );
    for term in ["目标", "strasse"] {
        let value = f.s.search_snippet(&file, &[term.into()]).unwrap().unwrap();
        let anchor: Anchor = serde_json::from_value(value["anchor"].clone()).unwrap();
        assert!(
            matches!(anchor.target,Target::Sheet{sheet:0,row:2,column:1,ref cell,..} if cell=="B2")
        );
        let resolved =
            f.s.anchor_api("content.anchor.resolve", &json!({"anchor":anchor}))
                .unwrap();
        let utf16: Range = serde_json::from_value(resolved["utf16Range"].clone()).unwrap();
        assert_eq!(
            from_utf16(&f.s.anchor_document(&file).unwrap().body, utf16).unwrap(),
            anchor.range
        );
    }
}

#[test]
fn real_pdf_and_word_extraction_adapt_to_correct_page_and_cell() {
    let mut f = F::new();
    let pdf = crate::pdf_index::fixture(&["first page", "target page"]);
    let file = f.add("pages.pdf", &pdf);
    let value =
        f.s.search_snippet(&file, &["target".into()])
            .unwrap()
            .unwrap();
    assert_eq!(value["anchor"]["target"], json!({"kind":"pdf","page":2}));
    let mut out = std::io::Cursor::new(vec![]);
    {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(&mut out);
        z.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        z.write_all("<w:document xmlns:w=\"urn:word\"><w:body><w:p><w:r><w:t>前😀</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>目标é</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>".as_bytes()).unwrap();
        z.finish().unwrap();
    }
    let file = f.add("table.docx", out.get_ref());
    let value =
        f.s.search_snippet(&file, &["目标".into()])
            .unwrap()
            .unwrap();
    assert_eq!(
        value["anchor"]["target"],
        json!({"kind":"word","block":1,"tableRow":0,"tableColumn":0,"cellParagraph":0})
    );
}

#[test]
fn selection_api_checks_utf16_quote_cache_and_physical_revision() {
    let mut f = F::new();
    let file = f.add("selection.txt", "中😀e\u{301}ß尾".as_bytes());
    let document = f.s.anchor_document(&file).unwrap();
    let request = json!({"source":document.source,"range":{"start":1,"end":3},"coordinate":"utf16","quote":"😀"});
    let resolved = f.s.anchor_api("content.anchor.create", &request).unwrap();
    assert_eq!(resolved["anchor"]["range"], json!({"start":1,"end":2}));
    for (field, value) in [
        ("coordinate", json!("bytes")),
        ("range", json!({"start":2,"end":3})),
        ("quote", json!("错误")),
    ] {
        let mut bad = request.clone();
        bad[field] = value;
        assert!(f.s.anchor_api("content.anchor.create", &bad).is_err());
    }
    let mut bad = resolved["anchor"].clone();
    bad["source"]["bodyHash"] = json!("forged");
    assert!(f
        .s
        .anchor_api("content.anchor.resolve", &json!({"anchor":bad}))
        .is_err());
    fs::write(&file.path, "已经改变了原件内容").unwrap();
    assert!(f
        .s
        .anchor_api(
            "content.anchor.resolve",
            &json!({"anchor":resolved["anchor"]})
        )
        .is_err());
}

#[test]
fn semantic_sample_anchor_clips_at_page_boundary_and_refuses_false_quote() {
    let doc = document(
        "甲😀\n乙页",
        vec![
            json!({"kind":"pdf","page":1,"start":1,"length":2}),
            json!({"kind":"pdf","page":2,"start":4,"length":2}),
        ],
    );
    assert!(doc.anchor(Range { start: 1, end: 4 }, None).is_err());
    let mut f = F::new();
    let file = f.add("sample.txt", "甲😀\n乙页".as_bytes());
    let anchor = f.s.sample_anchor(&file, 1, "😀\n乙页").unwrap();
    assert_eq!(anchor.range, Range { start: 1, end: 5 });
    assert!(f.s.sample_anchor(&file, 1, "伪造样本").is_err());
    assert!(f.s.sample_anchor(&file, -1, "甲").is_err());
    let pdf = f.add(
        "sample-pages.pdf",
        &crate::pdf_index::fixture(&["First", "Second"]),
    );
    let indexed = f.s.anchor_document(&pdf).unwrap();
    let unit = legacy_range(&indexed.locations[0], indexed.body.chars().count()).unwrap();
    let sample = slice(
        &indexed.body,
        Range {
            start: unit.start,
            end: indexed.body.chars().count(),
        },
    )
    .unwrap();
    let anchor = f.s.sample_anchor(&pdf, unit.start as i64, sample).unwrap();
    assert_eq!(anchor.range, unit);
    assert_eq!(anchor.target, Target::Pdf { page: 1 });
    assert!(!anchor.quote.contains("Second"));
}

#[test]
fn shared_wire_fixtures_match_rust_and_frontend_coordinates() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../scripts/search-eval/anchor-contract.json"
    ))
    .unwrap();
    for c in fixture["coordinates"].as_array().unwrap() {
        let range: Range = serde_json::from_value(c["range"].clone()).unwrap();
        let utf16: Range = serde_json::from_value(c["utf16Range"].clone()).unwrap();
        let text = c["text"].as_str().unwrap();
        assert_eq!(to_utf16(text, range).unwrap(), utf16, "{}", c["id"]);
        assert_eq!(from_utf16(text, utf16).unwrap(), range);
        assert_eq!(slice(text, range).unwrap(), c["quote"]);
    }
    for c in fixture["anchors"].as_array().unwrap() {
        let doc = document(
            c["body"].as_str().unwrap(),
            c["locations"].as_array().unwrap().clone(),
        );
        let anchor: Anchor = serde_json::from_value(c["anchor"].clone()).unwrap();
        doc.validate(&anchor).unwrap();
        assert_eq!(
            serde_json::to_value(doc.anchor(anchor.range, anchor.normalized_range).unwrap())
                .unwrap(),
            c["anchor"]
        );
    }
}

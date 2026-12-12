//! Versioned anchors in extracted-text Unicode scalar coordinates, never UTF-16.
use crate::{db::Store, model::*};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Range {
    pub start: usize,
    pub end: usize,
}
impl Range {
    pub fn checked(self, length: usize) -> Result<Self> {
        if self.start > self.end || self.end > length {
            return Err(err("ANCHOR_RANGE", "位置区间越界"));
        }
        Ok(self)
    }
    pub fn contains(self, other: Self) -> bool {
        self.start <= other.start && other.end <= self.end
    }
}
pub fn slice(text: &str, range: Range) -> Result<&str> {
    let start = scalar_to_byte(text, range.start)?;
    let end = scalar_to_byte(text, range.end)?;
    if start > end {
        return Err(err("ANCHOR_RANGE", "位置区间顺序无效"));
    }
    Ok(&text[start..end])
}
fn scalar_to_byte(text: &str, index: usize) -> Result<usize> {
    if let Some((byte, _)) = text.char_indices().nth(index) {
        return Ok(byte);
    }
    if index == text.chars().count() {
        return Ok(text.len());
    }
    Err(err("ANCHOR_RANGE", "字符位置越界"))
}
pub fn scalar_to_utf16(text: &str, index: usize) -> Result<usize> {
    Ok(text[..scalar_to_byte(text, index)?].encode_utf16().count())
}
pub fn utf16_to_scalar(text: &str, index: usize) -> Result<usize> {
    let mut units = 0;
    for (scalar, c) in text.chars().enumerate() {
        if units == index {
            return Ok(scalar);
        }
        units += c.len_utf16();
        if units > index {
            return Err(err("ANCHOR_RANGE", "UTF-16 位置不能分割代理项对"));
        }
    }
    if units == index {
        Ok(text.chars().count())
    } else {
        Err(err("ANCHOR_RANGE", "UTF-16 位置越界"))
    }
}
pub fn to_utf16(text: &str, range: Range) -> Result<Range> {
    range.checked(text.chars().count())?;
    Ok(Range {
        start: scalar_to_utf16(text, range.start)?,
        end: scalar_to_utf16(text, range.end)?,
    })
}
pub fn from_utf16(text: &str, range: Range) -> Result<Range> {
    if range.start > range.end {
        return Err(err("ANCHOR_RANGE", "位置区间顺序无效"));
    }
    Ok(Range {
        start: utf16_to_scalar(text, range.start)?,
        end: utf16_to_scalar(text, range.end)?,
    })
}

/// Normalization can expand, compose or reorder characters. Changed graphemes
/// map to their original envelope; unchanged text retains scalar precision.
/// Validate concatenation against the actual cached key rather than assuming it.
pub fn normalized_ranges(body: &str, normalized: &str, ranges: &[Range]) -> Result<Vec<Range>> {
    let length = normalized.chars().count();
    for range in ranges {
        range.checked(length)?;
        if range.start == range.end {
            return Err(err("ANCHOR_RANGE", "检索命中区间不能为空"));
        }
    }
    let mut mapped = vec![None::<Range>; ranges.len()];
    let mut original = 0;
    let mut keyed = 0;
    let mut rebuilt = String::with_capacity(normalized.len());
    for grapheme in body.graphemes(true) {
        let value = if grapheme.is_ascii() {
            grapheme.to_ascii_lowercase()
        } else {
            key(grapheme)
        };
        let n = value.chars().count();
        let count = grapheme.chars().count();
        let precise = grapheme == value || grapheme.is_ascii();
        for (i, range) in ranges.iter().enumerate() {
            if range.start < keyed + n && keyed < range.end {
                let part = if precise {
                    Range {
                        start: original + range.start.saturating_sub(keyed),
                        end: original + (range.end - keyed).min(count),
                    }
                } else {
                    Range {
                        start: original,
                        end: original + count,
                    }
                };
                mapped[i] = Some(match mapped[i] {
                    Some(old) => Range {
                        start: old.start,
                        end: part.end,
                    },
                    None => part,
                });
            }
        }
        rebuilt.push_str(&value);
        keyed += n;
        original += count;
    }
    if rebuilt != normalized {
        return Err(err(
            "ANCHOR_NORMALIZATION",
            "检索文本与原文坐标不能验证，请重建索引",
        ));
    }
    mapped
        .into_iter()
        .map(|r| r.ok_or_else(|| err("ANCHOR_RANGE", "检索位置不能映射到原文")))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Source {
    pub file_id: String,
    pub revision: String,
    pub identity: String,
    pub parser: i64,
    pub projection: String,
    pub body_hash: String,
}
impl Source {
    pub fn new(file: &FileRecord, body: &str) -> Self {
        Self {
            file_id: file.id.clone(),
            revision: file.revision.clone(),
            identity: file.identity.clone(),
            parser: crate::search::PARSER,
            projection: "extractedText".into(),
            body_hash: format!("{:x}", Sha256::digest(body.as_bytes())),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Target {
    Text,
    Pdf {
        page: usize,
    },
    Word {
        block: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        paragraph: Option<usize>,
        #[serde(rename = "tableRow", skip_serializing_if = "Option::is_none")]
        table_row: Option<usize>,
        #[serde(rename = "tableColumn", skip_serializing_if = "Option::is_none")]
        table_column: Option<usize>,
        #[serde(rename = "cellParagraph", skip_serializing_if = "Option::is_none")]
        cell_paragraph: Option<usize>,
    },
    Sheet {
        sheet: usize,
        #[serde(rename = "sheetName")]
        sheet_name: String,
        row: usize,
        column: usize,
        cell: String,
    },
}
impl Target {
    pub fn from_legacy(location: &Value) -> Result<Self> {
        let number = |name: &str| {
            location[name]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| err("ANCHOR_LOCATION", format!("位置字段 {name} 无效")))
        };
        let optional = |name: &str| {
            if location.get(name).is_some() {
                number(name).map(Some)
            } else {
                Ok(None)
            }
        };
        let target = match location["kind"].as_str() {
            Some("pdf") => Self::Pdf {
                page: number("page")?,
            },
            Some("word") => Self::Word {
                block: number("block")?,
                paragraph: optional("paragraph")?,
                table_row: optional("tableRow")?,
                table_column: optional("tableColumn")?,
                cell_paragraph: optional("cellParagraph")?,
            },
            Some("sheet") => Self::Sheet {
                sheet: number("sheet")?,
                sheet_name: location["sheetName"]
                    .as_str()
                    .ok_or_else(|| err("ANCHOR_LOCATION", "工作表名称缺失"))?
                    .into(),
                row: number("row")?,
                column: number("column")?,
                cell: location["cell"]
                    .as_str()
                    .ok_or_else(|| err("ANCHOR_LOCATION", "单元格地址缺失"))?
                    .into(),
            },
            _ => return Err(err("ANCHOR_LOCATION", "未知位置类型")),
        };
        target.validate()?;
        Ok(target)
    }
    pub fn validate(&self) -> Result<()> {
        let valid = match self {
            Self::Text => true,
            Self::Pdf { page } => *page > 0 && *page <= 500,
            Self::Word {
                block,
                paragraph,
                table_row,
                table_column,
                cell_paragraph,
            } => {
                *block < 5000
                    && paragraph.is_none_or(|n| n > 0 && n <= 5000)
                    && table_row.is_some() == table_column.is_some()
                    && cell_paragraph.is_none_or(|_| table_row.is_some())
                    && table_row.is_none_or(|n| n < 1000)
                    && table_column.is_none_or(|n| n < 100)
            }
            Self::Sheet {
                sheet,
                sheet_name,
                row,
                column,
                cell,
            } => {
                *sheet < 1000
                    && !sheet_name.is_empty()
                    && sheet_name.len() <= 4096
                    && *row > 0
                    && *row <= 1_048_576
                    && *column < 16_384
                    && *cell == cell_address(*row, *column)
            }
        };
        if valid {
            Ok(())
        } else {
            Err(err("ANCHOR_LOCATION", "页码或文档位置无效"))
        }
    }
}
pub fn cell_address(row: usize, column: usize) -> String {
    let mut n = column + 1;
    let mut address = String::new();
    while n > 0 {
        address.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    format!("{address}{row}")
}
pub fn legacy_range(location: &Value, body_len: usize) -> Result<Range> {
    let start = location["start"]
        .as_u64()
        .and_then(|n| n.checked_sub(1))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| err("ANCHOR_LOCATION", "旧位置必须从一开始"))?;
    let length = location["length"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| err("ANCHOR_LOCATION", "旧位置长度无效"))?;
    Range {
        start,
        end: start
            .checked_add(length)
            .ok_or_else(|| err("ANCHOR_RANGE", "位置长度溢出"))?,
    }
    .checked(body_len)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Anchor {
    pub version: u8,
    pub source: Source,
    pub range: Range,
    pub unit_range: Range,
    pub quote: String,
    pub target: Target,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normalized_range: Option<Range>,
}
pub struct Document {
    pub body: String,
    pub normalized: String,
    pub locations: Vec<Value>,
    pub source: Source,
}
impl Document {
    pub fn unit(&self, range: Range) -> Result<(Range, Target, Option<&Value>)> {
        let length = self.body.chars().count();
        range.checked(length)?;
        for location in &self.locations {
            let unit = legacy_range(location, length)?;
            if unit.contains(range) {
                return Ok((unit, Target::from_legacy(location)?, Some(location)));
            }
            if unit.start < range.end && range.start < unit.end {
                return Err(err("ANCHOR_LOCATION", "区间跨越页面、段落或单元格"));
            }
        }
        Ok((
            Range {
                start: 0,
                end: length,
            },
            Target::Text,
            None,
        ))
    }
    pub fn anchor(&self, range: Range, normalized_range: Option<Range>) -> Result<Anchor> {
        let (unit_range, target, _) = self.unit(range)?;
        let quote = slice(&self.body, range)?;
        if quote.is_empty() || quote.chars().count() > 4096 {
            return Err(err("ANCHOR_RANGE", "引用范围为 1～4096 个字符"));
        }
        if let Some(normalized) = normalized_range {
            if normalized_ranges(&self.body, &self.normalized, &[normalized])?[0] != range {
                return Err(err("ANCHOR_RANGE", "规范化坐标与原文区间不一致"));
            }
        }
        Ok(Anchor {
            version: 1,
            source: self.source.clone(),
            range,
            unit_range,
            quote: quote.into(),
            target,
            normalized_range,
        })
    }
    pub fn validate(&self, anchor: &Anchor) -> Result<()> {
        if anchor.version != 1 {
            return Err(err("ANCHOR_VERSION", "不支持的位置版本"));
        }
        if anchor.source != self.source {
            return Err(err("ANCHOR_STALE", "原文或索引版本已变化，请重新查找"));
        }
        anchor.target.validate()?;
        if *anchor != self.anchor(anchor.range, anchor.normalized_range)? {
            return Err(err("ANCHOR_MISMATCH", "选中文本或文档位置校验失败"));
        }
        Ok(())
    }
}
impl Store {
    pub fn anchor_document(&self, file: &FileRecord) -> Result<Document> {
        if file.kind=="image" {return Err(err("OCR_SOURCE","图片 OCR 位置请使用独立的 OCR 来源核验"))}
        if !self.search_enabled()? {
            return Err(err("INDEX_DISABLED", "正文索引已关闭"));
        }
        let cached:Option<(String,String,String)>=self.conn.query_row("SELECT body,body_key,locations FROM search.docs WHERE id=? AND revision=? AND identity=? AND path=? AND parser=? AND state='done'",params![file.id,file.revision,file.identity,file.path,crate::search::PARSER],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(sql_err)?;
        let (body, normalized, locations) =
            cached.ok_or_else(|| err("ANCHOR_STALE", "正文索引不可用或已过期"))?;
        let source = Source::new(file, &body);
        Ok(Document {
            body,
            normalized,
            source,
            locations: serde_json::from_str(&locations).map_err(|e| err("INDEX_INVALID", e))?,
        })
    }
    pub fn sample_anchor(&self, file: &FileRecord, start: i64, snippet: &str) -> Result<Anchor> {
        let document = self.anchor_document(file)?;
        let start = usize::try_from(start).map_err(|_| err("ANCHOR_RANGE", "样本位置无效"))?;
        let probe = Range {
            start,
            end: start
                .checked_add(1)
                .ok_or_else(|| err("ANCHOR_RANGE", "位置溢出"))?,
        };
        let (unit, _, _) = document.unit(probe)?;
        let end = start
            .checked_add(snippet.chars().count())
            .ok_or_else(|| err("ANCHOR_RANGE", "位置溢出"))?
            .min(unit.end);
        let range = Range { start, end };
        let quote = slice(&document.body, range)?;
        if !snippet.starts_with(quote) {
            return Err(err("ANCHOR_MISMATCH", "语义样本与当前原文不一致"));
        }
        document.anchor(range, None)
    }
    pub fn anchor_api(&self, action: &str, value: &Value) -> Result<Value> {
        if value.to_string().len() > 65_536 {
            return Err(err("INVALID_INPUT", "位置请求超出大小限制"));
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Resolve {
            anchor: Anchor,
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Create {
            source: Source,
            range: Range,
            coordinate: String,
            quote: String,
        }
        let (source, anchor, selection) = if action == "content.anchor.resolve" {
            let request: Resolve =
                serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
            (request.anchor.source.clone(), Some(request.anchor), None)
        } else {
            let request: Create =
                serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
            (request.source.clone(), None, Some(request))
        };
        let file = self.file_metadata(&source.file_id)?;
        let current = crate::fsops::inspect(std::path::Path::new(&file.path))?;
        if current.revision != file.revision
            || current.identity != file.identity
            || file.status != "available"
        {
            return Err(err("ANCHOR_STALE", "原件已变化，请刷新资料并重新查找"));
        }
        let document = self.anchor_document(&file)?;
        let anchor = if let Some(anchor) = anchor {
            document.validate(&anchor)?;
            anchor
        } else {
            let request = selection.unwrap();
            if source != document.source {
                return Err(err("ANCHOR_STALE", "原文或索引版本已变化"));
            }
            let range = match request.coordinate.as_str() {
                "unicodeScalar" => request.range,
                "utf16" => from_utf16(&document.body, request.range)?,
                _ => return Err(err("ANCHOR_RANGE", "未知字符坐标单位")),
            };
            let anchor = document.anchor(range, None)?;
            if anchor.quote != request.quote {
                return Err(err("ANCHOR_MISMATCH", "选中文本与原文区间不一致"));
            }
            anchor
        };
        Ok(json!({"utf16Range":to_utf16(&document.body,anchor.range)?,"anchor":anchor}))
    }
}

#[cfg(test)]
#[path = "anchors_tests.rs"]
mod tests;

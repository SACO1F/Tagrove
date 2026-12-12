use super::{Excerpt, ExportSnapshot, ImageInput, Request, Source, HTML_DOCUMENT};
use crate::{
    boards::{Content, Relation},
    fsops,
    model::{err, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufReader, Read, Seek, Write},
    path::{Path, PathBuf},
};
use zip::{write::SimpleFileOptions, ZipWriter};

const MAX_IMAGE_BYTES: u64 = 512 * 1024 * 1024;

#[path = "board_export_html.rs"]
mod reading;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct WriteRequest {
    pub(crate) board: Request,
    path: PathBuf,
    #[serde(default)]
    image_reference_ids: BTreeSet<String>,
}

impl WriteRequest {
    pub(crate) fn parse(value: &Value) -> Result<Self> {
        let request: Self =
            serde_json::from_value(value.clone()).map_err(|e| err("INVALID_INPUT", e))?;
        if !request.path.is_absolute()
            || !request
                .path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
        {
            return Err(err("BOARD_EXPORT_PATH", "请选择 ZIP 文件的完整保存位置"));
        }
        if request.image_reference_ids.len() > crate::boards::MAX_NODES {
            return Err(err("INVALID_INPUT", "选中的图像引用过多"));
        }
        Ok(request)
    }
}

#[derive(Serialize)]
pub(super) struct Asset {
    path: String,
    bytes: u64,
    sha256: String,
}

fn io_error(error: impl std::fmt::Display) -> String {
    err("BOARD_EXPORT_IO", error)
}

impl ExportSnapshot {
    pub(crate) fn write_zip(mut self, request: WriteRequest) -> Result<Value> {
        let mut selected = BTreeMap::new();
        let mut omitted = Vec::new();
        for id in &request.image_reference_ids {
            match self.manifest.sources.get(id) {
                Some(Source::Saved {
                    image: Some(image), ..
                }) => {
                    selected.insert(id, image);
                }
                Some(
                    Source::ReferenceMissing
                    | Source::Saved {
                        excerpt: Excerpt::Image { .. },
                        ..
                    },
                ) => {
                    omitted.push(id);
                }
                _ => return Err(err("INVALID_INPUT", "只能选择当前研究板上的图像引用")),
            }
        }

        let path = &request.path;
        if path.try_exists().map_err(io_error)? {
            return Err(err("BOARD_EXPORT_PATH", "文件已存在，请使用其他名称"));
        }
        let parent = path
            .parent()
            .ok_or_else(|| err("BOARD_EXPORT_PATH", "请选择保存位置"))?;
        let mut output = tempfile::NamedTempFile::new_in(parent).map_err(io_error)?;
        {
            let mut zip = ZipWriter::new(output.as_file_mut());
            let mut remaining = MAX_IMAGE_BYTES;
            for (index, (id, image)) in selected.into_iter().enumerate() {
                let asset = copy_image(&mut zip, image, index + 1, remaining)?;
                remaining -= asset.bytes;
                self.manifest.images.insert(id.clone(), asset);
            }
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            zip.start_file(self.manifest.document, options)
                .map_err(io_error)?;
            zip.write_all(self.markdown().as_bytes())
                .map_err(io_error)?;
            if let Some(name) = self.manifest.html_document {
                zip.start_file(name, options).map_err(io_error)?;
                zip.write_all(self.reading_html().as_bytes())
                    .map_err(io_error)?;
            }
            zip.start_file("sources.json", options).map_err(io_error)?;
            serde_json::to_writer_pretty(&mut zip, &self.manifest).map_err(io_error)?;
            zip.finish().map_err(io_error)?;
        }
        output.as_file().sync_all().map_err(io_error)?;
        output.persist_noclobber(path).map_err(io_error)?;
        Ok(json!({
            "path": path,
            "boardVersion": self.board.version,
            "imageCount": self.manifest.images.len(),
            "omittedImageReferenceIds": omitted,
        }))
    }

    fn markdown(&self) -> String {
        let mut md = format!(
            "# {}\n\n研究板版本 {} · [来源清单](sources.json)\n\n",
            inline(&self.board.title),
            self.board.version
        );
        if self.manifest.selected_node_ids.is_some() {
            md.push_str("导出范围：选定卡片\n\n");
        }
        if let Some(publication) = &self.manifest.publication {
            md.push_str(&format!("[打开离线阅读页]({HTML_DOCUMENT})\n\n"));
            if let Some(author) = &publication.author {
                md.push_str(&format!("署名 · {}\n\n", inline(author)));
            }
            if let Some(license) = &publication.license {
                md.push_str("许可说明\n\n");
                push_text(&mut md, license);
            }
        }
        let numbers: BTreeMap<_, _> = self.board.nodes.keys().zip(1..).collect();
        for (id, node) in &self.board.nodes {
            let heading = match &node.content {
                Content::Group { title } => format!("分组 · {}", inline(title)),
                Content::Text { .. } => "文字卡片".into(),
                Content::Reference { .. } => "引用卡片".into(),
            };
            md.push_str(&format!("## {}. {heading}\n\n", numbers[id]));
            if let Some(parent) = &node.parent_id {
                md.push_str(&format!("所属分组：卡片 {}\n\n", numbers[parent]));
            }
            match &node.content {
                Content::Text { text } => push_text(&mut md, text),
                Content::Group { .. } => {}
                Content::Reference { reference_id } => {
                    self.push_reference(&mut md, reference_id);
                }
            }
        }
        if !self.board.edges.is_empty() {
            md.push_str("## 关系连线\n\n");
            for edge in self.board.edges.values() {
                let relation = relation_label(&edge.relation);
                md.push_str(&format!(
                    "- 卡片 {} → 卡片 {} · {relation}",
                    numbers[&edge.source], numbers[&edge.target]
                ));
                if !edge.label.trim().is_empty() {
                    md.push_str(&format!(" · {}", inline(&edge.label)));
                }
                md.push('\n');
            }
        }
        md
    }

    fn push_reference(&self, md: &mut String, id: &str) {
        md.push_str(&format!("引用 ID：{}\n\n", inline(id)));
        let Source::Saved {
            availability,
            source_name,
            note,
            excerpt,
            ..
        } = &self.manifest.sources[id]
        else {
            md.push_str("引用已移除或缺失。\n\n");
            return;
        };
        md.push_str(&format!(
            "来源：{} · {}\n\n",
            inline(source_name.as_deref().unwrap_or("未找到原件")),
            availability.label(),
        ));
        match excerpt {
            Excerpt::Text { quote, .. } => push_text(md, quote),
            Excerpt::Image { rect } => {
                md.push_str(&format!(
                    "保存区域：左 {:.2}% · 上 {:.2}% · 宽 {:.2}% · 高 {:.2}%\n\n",
                    rect.x * 100.,
                    rect.y * 100.,
                    rect.width * 100.,
                    rect.height * 100.
                ));
                if let Some(image) = self.manifest.images.get(id) {
                    md.push_str(&format!("![引用原图]({})\n\n", image.path));
                }
            }
        }
        if !note.trim().is_empty() {
            md.push_str("引用备注\n\n");
            push_text(md, note);
        }
    }
}

fn relation_label(relation: &Relation) -> &'static str {
    match relation {
        Relation::Related => "相关",
        Relation::Supports => "支持",
        Relation::Contrasts => "对照",
    }
}

fn inline(text: &str) -> String {
    escape(&text.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn escape(text: &str) -> String {
    let mut escaped = String::new();
    for ch in text.chars() {
        if ch.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn push_text(md: &mut String, text: &str) {
    for line in text.replace("\r\n", "\n").replace('\r', "\n").split('\n') {
        md.push_str("> ");
        md.push_str(&escape(line));
        md.push_str("  \n");
    }
    md.push('\n');
}

impl ImageInput {
    fn open_checked(&self) -> Result<(File, u64)> {
        let path = Path::new(&self.path);
        let meta = fs::symlink_metadata(path).map_err(|_| changed_image())?;
        if fsops::is_link(&meta) || !meta.is_file() {
            return Err(changed_image());
        }
        let file = File::open(path).map_err(|_| changed_image())?;
        let bytes = self.checked_bytes(&file)?;
        Ok((file, bytes))
    }

    fn checked_bytes(&self, file: &File) -> Result<u64> {
        let metadata = file.metadata().map_err(|_| changed_image())?;
        if !metadata.is_file()
            || fsops::identity(file) != self.identity
            || fsops::revision(&metadata) != self.revision
        {
            return Err(changed_image());
        }
        Ok(metadata.len())
    }
}

fn changed_image() -> String {
    err(
        "FILE_CHANGED",
        "选中的原图已变化或无法读取，请刷新来源后重试",
    )
}

fn copy_image<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    image: &ImageInput,
    index: usize,
    remaining: u64,
) -> Result<Asset> {
    let (mut input, bytes) = image.open_checked()?;
    if bytes > remaining {
        return Err(err("BOARD_EXPORT_LIMIT", "选定图片总大小超过 512 MiB"));
    }
    let reader = image::ImageReader::new(BufReader::new(&mut input))
        .with_guessed_format()
        .map_err(io_error)?;
    let extension = match reader.format() {
        Some(image::ImageFormat::Png) => "png",
        Some(image::ImageFormat::Jpeg) => "jpg",
        Some(image::ImageFormat::WebP) => "webp",
        Some(image::ImageFormat::Gif) => "gif",
        Some(image::ImageFormat::Bmp) => "bmp",
        _ => return Err(err("BOARD_EXPORT_IMAGE", "选中的原图格式无法识别")),
    };
    reader
        .into_dimensions()
        .map_err(|_| err("BOARD_EXPORT_IMAGE", "选中的原图无法读取尺寸"))?;
    input.rewind().map_err(io_error)?;
    let path = format!("assets/image-{index:04}.{extension}");
    zip.start_file(
        &path,
        SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
    )
    .map_err(io_error)?;
    let mut digest = Sha256::new();
    let mut remaining = bytes;
    let mut buffer = [0; 64 * 1024];
    while remaining > 0 {
        let length = remaining.min(buffer.len() as u64) as usize;
        input
            .read_exact(&mut buffer[..length])
            .map_err(|_| changed_image())?;
        zip.write_all(&buffer[..length]).map_err(io_error)?;
        digest.update(&buffer[..length]);
        remaining -= length as u64;
    }
    image.checked_bytes(&input)?;
    // Reopen the pathname as well to detect replacement while the old handle stayed open.
    image.open_checked()?;
    Ok(Asset {
        path,
        bytes,
        sha256: format!("{:x}", digest.finalize()),
    })
}

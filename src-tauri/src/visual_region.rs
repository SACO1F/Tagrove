//! Source-bound upright regions and bounded crop encoding; no cache or public API.
use crate::{
    db::Store,
    evidence_refs::{Body, ImageSource, Rect},
    model::*,
};
use image::metadata::Orientation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pixels {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub image_width: u32,
    pub image_height: u32,
}

pub(crate) fn bounds(
    rect: &Rect,
    width: u32,
    height: u32,
    orientation: Orientation,
) -> Result<Pixels> {
    rect.check()?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 40_000_000 {
        return Err(err("VISUAL_LIMIT", "区域图片尺寸无效或超过4000万像素"));
    }
    let (width, height) = match orientation {
        Orientation::Rotate90
        | Orientation::Rotate270
        | Orientation::Rotate90FlipH
        | Orientation::Rotate270FlipH => (height, width),
        _ => (width, height),
    };
    // Cover every touched pixel. Clamp only the existing Rect roundoff tolerance.
    let x = (rect.x.min(1.0) * f64::from(width)).floor() as u32;
    let y = (rect.y.min(1.0) * f64::from(height)).floor() as u32;
    let right = ((rect.x + rect.width).min(1.0) * f64::from(width)).ceil() as u32;
    let bottom = ((rect.y + rect.height).min(1.0) * f64::from(height)).ceil() as u32;
    if right <= x || bottom <= y {
        return Err(err("INVALID_INPUT", "区域没有覆盖有效像素"));
    }
    Ok(Pixels {
        x,
        y,
        width: right - x,
        height: bottom - y,
        image_width: width,
        image_height: height,
    })
}

pub(crate) fn for_source(
    store: &Store,
    source: &ImageSource,
    rect: &Rect,
    width: u32,
    height: u32,
    orientation: Orientation,
) -> Result<Pixels> {
    let body = Body::Image {
        source: source.clone(),
        rect: rect.clone(),
    };
    body.check()?;
    store.evidence_current(&body, true)?;
    bounds(rect, width, height, orientation)
}

const PREPROCESS: &str = "upright-region-floor-ceil-png-v1";
const PNG_LIMIT: usize = 8 * 1024 * 1024;
#[derive(Debug)]
pub(crate) struct Prepared {
    pub pixels: Pixels,
    pub png: Vec<u8>,
    pub source_digest: String,
    pub crop_digest: String,
    pub source: ImageSource,
    pub preprocessing: &'static str,
}
struct BoundedPng(std::io::Cursor<Vec<u8>>);
impl std::io::Write for BoundedPng {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.0.position().saturating_add(bytes.len() as u64) > PNG_LIMIT as u64 {
            return Err(std::io::Error::other("region PNG exceeds 8 MiB"));
        }
        std::io::Write::write(&mut self.0, bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl std::io::Seek for BoundedPng {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        let position = std::io::Seek::seek(&mut self.0, pos)?;
        if position > PNG_LIMIT as u64 {
            return Err(std::io::Error::other("region PNG seek exceeds limit"));
        }
        Ok(position)
    }
}
fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn prepare(store: &Store, source: &ImageSource, rect: &Rect) -> Result<Prepared> {
    use image::ImageDecoder;
    store.evidence_current(
        &Body::Image {
            source: source.clone(),
            rect: rect.clone(),
        },
        true,
    )?;
    rect.check()?;
    let snapshot = crate::visual_index::source(store, &source.file_id)?;
    let reader = image::ImageReader::new(std::io::Cursor::new(&snapshot.bytes))
        .with_guessed_format()
        .map_err(|e| err("VISUAL_SOURCE", e))?;
    let mut decoder = reader.into_decoder().map_err(|e| err("VISUAL_SOURCE", e))?;
    let (width, height) = decoder.dimensions();
    let orientation = decoder.orientation().map_err(|e| err("VISUAL_SOURCE", e))?;
    let pixels = bounds(rect, width, height, orientation)?;
    let mut image =
        image::DynamicImage::from_decoder(decoder).map_err(|e| err("VISUAL_SOURCE", e))?;
    image.apply_orientation(orientation);
    let crop = image.crop_imm(pixels.x, pixels.y, pixels.width, pixels.height);
    let mut output = BoundedPng(std::io::Cursor::new(Vec::new()));
    crop.write_to(&mut output, image::ImageFormat::Png)
        .map_err(|e| err("VISUAL_LIMIT", e))?;
    let png = output.0.into_inner();
    let prepared = Prepared {
        pixels,
        crop_digest: digest(&png),
        png,
        source_digest: snapshot.digest,
        source: source.clone(),
        preprocessing: PREPROCESS,
    };
    validate(store, &prepared)?;
    Ok(prepared)
}
pub(crate) fn validate(store: &Store, prepared: &Prepared) -> Result<()> {
    validate_source(store, &prepared.source, &prepared.source_digest)
}
pub(crate) fn validate_source(store: &Store, source: &ImageSource, digest: &str) -> Result<()> {
    let fresh = crate::visual_index::source(store, &source.file_id)?;
    if fresh.file.revision != source.revision
        || fresh.file.identity != source.identity
        || fresh.digest != digest
    {
        return Err(err("VISUAL_STALE", "区域来源已变化"));
    }
    Ok(())
}
fn encode_with(
    shared: &std::sync::Arc<std::sync::Mutex<Store>>,
    source: &ImageSource,
    rect: &Rect,
    current: &dyn Fn() -> bool,
    encoder: impl FnOnce(&std::path::Path, &[u8]) -> Result<serde_json::Value>,
) -> Result<(Prepared, serde_json::Value)> {
    if !current() {
        return Err(err("VISUAL_CANCELLED", "区域编码已取消"));
    }
    let (prepared, cap) = {
        let store = shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?;
        (
            prepare(&store, source, rect)?,
            crate::visual_capability::location(&store.root),
        )
    };
    if !current() {
        return Err(err("VISUAL_CANCELLED", "区域编码已取消"));
    }
    let vector = encoder(&cap, &prepared.png)?;
    crate::visual_index::vector(&vector)?;
    if !current() {
        return Err(err("VISUAL_CANCELLED", "区域编码已取消"));
    }
    validate(
        &*shared
            .lock()
            .map_err(|_| err("VISUAL_STORAGE", "资料库锁异常"))?,
        &prepared,
    )?;
    Ok((prepared, vector))
}
pub(crate) fn encode(
    shared: &std::sync::Arc<std::sync::Mutex<Store>>,
    source: &ImageSource,
    rect: &Rect,
    generation: i64,
    current: &dyn Fn() -> bool,
) -> Result<(Prepared, serde_json::Value)> {
    encode_with(shared, source, rect, current, |cap, png| {
        crate::visual_host::encode_image(cap, png, generation, current)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: f64, y: f64, width: f64, height: f64) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    #[test]
    fn fractional_edges_cover_touched_pixels_and_tiny_regions() {
        let p = bounds(
            &rect(0.125, 0.25, 0.5, 0.5),
            10,
            8,
            Orientation::NoTransforms,
        )
        .unwrap();
        assert_eq!((p.x, p.y, p.width, p.height), (1, 2, 6, 4));
        let p = bounds(
            &rect(0.999999, 0.999999, 0.000001, 0.000001),
            100,
            80,
            Orientation::NoTransforms,
        )
        .unwrap();
        assert_eq!((p.x, p.y, p.width, p.height), (99, 79, 1, 1));
    }
    #[test]
    fn invalid_values_dimensions_and_empty_pixels_rejected() {
        for r in [
            rect(f64::NAN, 0., 1., 1.),
            rect(0., 0., f64::INFINITY, 1.),
            rect(-0.1, 0., 0.5, 1.),
            rect(0., 0., 0., 1.),
            rect(0.8, 0., 0.3, 1.),
            rect(1., 0., 1e-10, 1.),
        ] {
            assert!(bounds(&r, 20, 30, Orientation::NoTransforms).is_err());
        }
        for (w, h) in [(0, 1), (1, 0), (u32::MAX, u32::MAX), (8000, 8000)] {
            assert!(bounds(&rect(0., 0., 1., 1.), w, h, Orientation::NoTransforms).is_err());
        }
    }
    #[test]
    fn all_exif_directions_use_upright_coordinates() {
        let first_pixels = [0, 2, 5, 3, 0, 3, 5, 2];
        for exif in 1..=8 {
            let orientation = Orientation::from_exif(exif).unwrap();
            let mut img = image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(3, 2, |x, y| {
                image::Rgb([(y * 3 + x) as u8, 0, 0])
            }));
            img.apply_orientation(orientation);
            let p = bounds(
                &rect(
                    0.,
                    0.,
                    1. / f64::from(img.width()),
                    1. / f64::from(img.height()),
                ),
                3,
                2,
                orientation,
            )
            .unwrap();
            assert_eq!((p.image_width, p.image_height), (img.width(), img.height()));
            assert_eq!((p.x, p.y, p.width, p.height), (0, 0, 1, 1));
            assert_eq!(
                img.to_rgb8().get_pixel(p.x, p.y)[0],
                first_pixels[usize::from(exif - 1)]
            );
        }
    }
    #[test]
    fn source_change_is_rejected_without_rebinding() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("source.png");
        image::RgbImage::new(3, 2).save(&path).unwrap();
        let mut store = Store::open(&temp.path().join("library")).unwrap();
        store
            .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let id: String = store
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let file = store.file_metadata(&id).unwrap();
        let source = ImageSource {
            file_id: id,
            revision: file.revision,
            identity: file.identity,
        };
        let area = rect(0., 0., 1., 1.);
        assert!(for_source(&store, &source, &area, 3, 2, Orientation::NoTransforms).is_ok());
        std::fs::write(&path, b"changed source").unwrap();
        assert!(
            for_source(&store, &source, &area, 3, 2, Orientation::NoTransforms)
                .unwrap_err()
                .contains("ANCHOR_STALE")
        );
    }
}

#[cfg(test)]
mod crop_tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    fn fixture() -> (
        tempfile::TempDir,
        Arc<Mutex<Store>>,
        ImageSource,
        std::path::PathBuf,
    ) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("image.png");
        image::RgbImage::from_fn(8, 4, |x, y| image::Rgb([x as u8, y as u8, 80]))
            .save(&path)
            .unwrap();
        let mut store = Store::open(&temp.path().join("library")).unwrap();
        store
            .add_file_with_ai(&crate::fsops::inspect(&path).unwrap(), false)
            .unwrap();
        let id: String = store
            .conn
            .query_row("SELECT id FROM files", [], |r| r.get(0))
            .unwrap();
        let f = store.file_metadata(&id).unwrap();
        (
            temp,
            Arc::new(Mutex::new(store)),
            ImageSource {
                file_id: id,
                revision: f.revision,
                identity: f.identity,
            },
            path,
        )
    }
    fn area() -> Rect {
        Rect {
            x: 0.25,
            y: 0.25,
            width: 0.5,
            height: 0.5,
        }
    }
    fn vector() -> serde_json::Value {
        let mut v = vec![0.; 512];
        v[0] = 1.;
        serde_json::json!({"spaceId":crate::visual_host::SPACE,"vector":v})
    }
    #[test]
    fn prepared_crop_pixels_and_digests_match_source() {
        let (_t, s, source, path) = fixture();
        let p = prepare(&s.lock().unwrap(), &source, &area()).unwrap();
        let image = image::load_from_memory(&p.png).unwrap().to_rgb8();
        assert_eq!(image.dimensions(), (4, 2));
        assert_eq!(image.get_pixel(0, 0).0, [2, 1, 80]);
        assert_eq!(image.get_pixel(3, 1).0, [5, 2, 80]);
        assert_eq!(p.source_digest, digest(&std::fs::read(path).unwrap()));
        assert_eq!(p.crop_digest, digest(&p.png));
        assert_eq!(p.preprocessing, PREPROCESS);
    }
    #[test]
    fn inference_releases_store_and_changed_source_cannot_publish() {
        let (_t, s, source, path) = fixture();
        let result = encode_with(&s, &source, &area(), &|| true, |_, _| {
            assert!(s.try_lock().is_ok());
            std::fs::write(path, b"changed").unwrap();
            Ok(vector())
        });
        assert!(result.is_err());
    }
    #[test]
    fn cancellation_and_invalid_vector_cannot_publish() {
        let (_t, s, source, _) = fixture();
        assert!(encode_with(&s, &source, &area(), &|| false, |_, _| panic!(
            "must not encode"
        ))
        .unwrap_err()
        .contains("VISUAL_CANCELLED"));
        let cancelled = std::cell::Cell::new(false);
        assert!(
            encode_with(&s, &source, &area(), &|| !cancelled.get(), |_, _| {
                cancelled.set(true);
                Ok(vector())
            })
            .is_err()
        );
        assert!(encode_with(&s, &source, &area(), &|| true, |_, _| Ok(
            serde_json::json!({"spaceId":"wrong","vector":[]})
        ))
        .is_err());
    }
    #[test]
    fn png_output_is_bounded_before_allocation() {
        use std::io::{Seek, SeekFrom, Write};
        let mut out = BoundedPng(std::io::Cursor::new(Vec::new()));
        out.seek(SeekFrom::Start(PNG_LIMIT as u64 - 16)).unwrap();
        assert!(out.write_all(&[0; 32]).is_err());
        assert!(out.0.get_ref().is_empty());
        assert!(out.seek(SeekFrom::Start(PNG_LIMIT as u64 + 1)).is_err());
    }
    #[test]
    #[ignore = "Explicit approved model region encoding in an isolated library"]
    fn real_region_encoding() {
        let (_t, s, source, _) = fixture();
        let repo = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../")
            .canonicalize()
            .unwrap();
        let base = repo.join("qa/visual-encoder/private-capability");
        let target = crate::visual_capability::location(&s.lock().unwrap().root);
        let mut pending = vec![base.clone()];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                let dest = target.join(p.strip_prefix(&base).unwrap());
                if p.is_dir() {
                    std::fs::create_dir_all(&dest).unwrap();
                    pending.push(p)
                } else {
                    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
                    std::fs::copy(p, dest).unwrap();
                }
            }
        }
        let (prepared, v) = encode(&s, &source, &area(), 3, &|| true).unwrap();
        assert_eq!((prepared.pixels.width, prepared.pixels.height), (4, 2));
        assert_eq!(v["vector"].as_array().unwrap().len(), 512);
    }
}

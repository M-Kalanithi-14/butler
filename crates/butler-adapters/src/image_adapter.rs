//! Raster images: size, colour type, perceptual hash, pixel hash (SPEC §8.4).
//! shortcut: EXIF is not read; add a small EXIF subset (camera, date, orientation) when users ask for it.
use super::*;
use image::imageops::FilterType;
use serde_json::{json, Value};

pub struct Img;

const EXT: &[&str] = &["png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"];
/// Perceptual distance at or below this means "looks the same" (SPEC §8.4: small distance).
const SIMILAR: u32 = 10;

/// 64-bit difference hash: 9x8 greyscale, one bit per left>right neighbour pair.
fn dhash(img: &image::DynamicImage) -> u64 {
    let g = image::imageops::resize(&img.to_luma8(), 9, 8, FilterType::Triangle);
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h = (h << 1) | (g.get_pixel(x, y).0[0] > g.get_pixel(x + 1, y).0[0]) as u64;
        }
    }
    h
}

impl FormatAdapter for Img {
    fn id(&self) -> &'static str {
        "image"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        EXT
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        let magic = image::guess_format(head).is_ok();
        Detection {
            confidence: match (EXT.contains(&ext_of(path).as_str()), magic) {
                (true, true) => 95,
                (false, true) => 50,
                _ => 0,
            },
        }
    }
    fn default_policy(&self) -> Policy {
        Policy::Store
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let bytes = read_all(input, limits)?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| AdapterError::Io(e.to_string()))?;
        let mut lim = image::Limits::default();
        lim.max_alloc = Some(limits.max_uncompressed_bytes.min(512 << 20));
        reader.limits(lim);
        let format = reader
            .format()
            .map(|f| format!("{f:?}").to_lowercase())
            .unwrap_or_default();
        let img = reader
            .decode()
            .map_err(|e| AdapterError::Parse(e.to_string()))?;
        let rgba = img.to_rgba8();
        Ok(json!({
            "width": img.width(), "height": img.height(), "color": format!("{:?}", img.color()), "format": format,
            "phash": format!("{:016x}", dhash(&img)),
            "pixels": blake3::hash(rgba.as_raw()).to_hex().to_string(),
            "blake3": blake3::hash(&bytes).to_hex().to_string(),
        }))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("image", 1, opts);
        let dims = |c: &Canonical| format!("{}x{}", c["width"], c["height"]);
        if dims(a) != dims(b) {
            cs.push(
                Change::new(Op::Modify, "dimensions", "image")
                    .before(dims(a))
                    .after(dims(b)),
            );
        }
        if a["color"] != b["color"] {
            cs.push(
                Change::new(Op::Modify, "color_type", "image")
                    .before(a["color"].as_str().unwrap_or(""))
                    .after(b["color"].as_str().unwrap_or("")),
            );
        }
        if a["pixels"] != b["pixels"] {
            let h = |c: &Canonical| {
                u64::from_str_radix(c["phash"].as_str().unwrap_or("0"), 16).unwrap_or(0)
            };
            let d = (h(a) ^ h(b)).count_ones();
            let kind = if d <= SIMILAR {
                "pixels_similar"
            } else {
                "pixels_changed"
            };
            let mut c = Change::new(Op::Modify, kind, "image");
            c.label = Some(format!("perceptual distance {d} of 64"));
            cs.push(c);
        }
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("width".to_string(), c["width"].clone()),
            ("height".to_string(), c["height"].clone()),
            ("color".to_string(), c["color"].clone()),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32) -> image::RgbImage {
        image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([
                (x * 255 / w) as u8,
                (y * 255 / h) as u8,
                ((x / 16 + y / 16) % 2 * 200) as u8,
            ])
        })
    }
    fn enc(img: &image::RgbImage, f: image::ImageFormat) -> Vec<u8> {
        let mut v = std::io::Cursor::new(vec![]);
        img.write_to(&mut v, f).unwrap();
        v.into_inner()
    }
    fn ex(b: &[u8]) -> Canonical {
        Img.extract(&mut &b[..], &Limits::default()).unwrap()
    }

    #[test]
    fn reencode_is_similar_and_crop_changes_dimensions() {
        let p = picture(128, 96);
        let jpeg = enc(&p, image::ImageFormat::Jpeg);
        // decode and re-encode: new bytes, same size, tiny pixel drift
        let again = enc(
            &image::load_from_memory(&jpeg).unwrap().to_rgb8(),
            image::ImageFormat::Jpeg,
        );
        let cs = Img
            .diff(&ex(&jpeg), &ex(&again), &DiffOptions::default())
            .unwrap();
        assert!(
            cs.changes.iter().all(|c| c.kind == "pixels_similar"),
            "{cs:?}"
        );
        let cropped = enc(
            &image::imageops::crop_imm(&p, 0, 0, 100, 96).to_image(),
            image::ImageFormat::Png,
        );
        let cs = Img
            .diff(
                &ex(&enc(&p, image::ImageFormat::Png)),
                &ex(&cropped),
                &DiffOptions::default(),
            )
            .unwrap();
        assert!(
            cs.changes.iter().any(|c| c.kind == "dimensions"
                && c.before.as_deref() == Some("128x96")
                && c.after.as_deref() == Some("100x96")),
            "{cs:?}"
        );
        // lossless re-encode: bytes differ, pixels do not
        let png = enc(&p, image::ImageFormat::Png);
        let bmp = enc(&p, image::ImageFormat::Bmp);
        assert!(Img
            .diff(&ex(&png), &ex(&bmp), &DiffOptions::default())
            .unwrap()
            .is_empty());
    }

    #[test]
    fn corrupt_is_an_error() {
        assert!(Img
            .extract(&mut &b"\x89PNG\r\n\x1a\nbroken"[..], &Limits::default())
            .is_err());
    }
}

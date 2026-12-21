//! DICOM: top-level header tags, pixel data hash, frame count (SPEC §8.4).
//! A small reader of its own: explicit and implicit VR little endian, encapsulated pixel data.
//! shortcut: big-endian and deflated transfer syntaxes are refused (binary view); nested sequence items are hashed, not listed.
#![allow(clippy::chunks_exact_to_as_chunks)] // the as_chunks form needs a newer toolchain than CI pins
use super::*;
use serde_json::{json, Value};

pub struct Dicom;

const LONG_VR: &[&str] = &[
    "OB", "OD", "OF", "OL", "OV", "OW", "SQ", "UC", "UR", "UT", "UN", "SV", "UV",
];
const NAMES: &[(u32, &str)] = &[
    (0x0008_0016, "SOPClassUID"),
    (0x0008_0020, "StudyDate"),
    (0x0008_0060, "Modality"),
    (0x0008_0070, "Manufacturer"),
    (0x0008_103E, "SeriesDescription"),
    (0x0010_0010, "PatientName"),
    (0x0010_0020, "PatientID"),
    (0x0010_0030, "PatientBirthDate"),
    (0x0010_0040, "PatientSex"),
    (0x0018_0050, "SliceThickness"),
    (0x0020_000D, "StudyInstanceUID"),
    (0x0020_000E, "SeriesInstanceUID"),
    (0x0028_0002, "SamplesPerPixel"),
    (0x0028_0008, "NumberOfFrames"),
    (0x0028_0010, "Rows"),
    (0x0028_0011, "Columns"),
    (0x0028_0100, "BitsAllocated"),
];

struct Elem {
    tag: u32,
    vr: String,
    value: std::ops::Range<usize>,
    next: usize,
}

fn u16le(b: &[u8], i: usize) -> Result<u16, AdapterError> {
    b.get(i..i + 2)
        .map(|x| u16::from_le_bytes([x[0], x[1]]))
        .ok_or_else(trunc)
}
fn u32le(b: &[u8], i: usize) -> Result<u32, AdapterError> {
    b.get(i..i + 4)
        .map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
        .ok_or_else(trunc)
}
fn trunc() -> AdapterError {
    AdapterError::Parse("DICOM data ends early; the file is damaged".into())
}

/// Offset just after a run of items ended by a sequence delimiter (FFFE,E0DD). Works for nested undefined lengths.
fn skip_undefined(
    b: &[u8],
    mut pos: usize,
    explicit: bool,
    depth: u32,
) -> Result<usize, AdapterError> {
    if depth > 32 {
        return Err(AdapterError::TooLarge(
            "DICOM sequences are nested too deep".into(),
        ));
    }
    loop {
        let tag = (u16le(b, pos)? as u32) << 16 | u16le(b, pos + 2)? as u32;
        let len = u32le(b, pos + 4)?;
        pos += 8;
        match (tag, len) {
            (0xFFFE_E0DD, _) => return Ok(pos),
            (0xFFFE_E000, 0xFFFF_FFFF) => {
                // an item of undefined length holds elements up to (FFFE,E00D)
                loop {
                    if u16le(b, pos)? == 0xFFFE && u16le(b, pos + 2)? == 0xE00D {
                        pos += 8;
                        break;
                    }
                    pos = element(b, pos, explicit, depth + 1)?.next;
                }
            }
            (0xFFFE_E000, n) => {
                pos = pos
                    .checked_add(n as usize)
                    .filter(|p| *p <= b.len())
                    .ok_or_else(trunc)?
            }
            _ => {
                return Err(AdapterError::Parse(
                    "unexpected tag inside a DICOM sequence".into(),
                ))
            }
        }
    }
}

fn element(b: &[u8], pos: usize, explicit: bool, depth: u32) -> Result<Elem, AdapterError> {
    let tag = (u16le(b, pos)? as u32) << 16 | u16le(b, pos + 2)? as u32;
    let (vr, len, head) = if explicit && (tag >> 16) != 0xFFFE {
        let vr = std::str::from_utf8(b.get(pos + 4..pos + 6).ok_or_else(trunc)?)
            .map_err(|_| AdapterError::Parse("bad VR".into()))?
            .to_string();
        if LONG_VR.contains(&vr.as_str()) {
            (vr, u32le(b, pos + 8)?, 12)
        } else {
            (vr.clone(), u16le(b, pos + 6)? as u32, 8)
        }
    } else {
        ("??".to_string(), u32le(b, pos + 4)?, 8)
    };
    let start = pos + head;
    if len == 0xFFFF_FFFF {
        let end = skip_undefined(b, start, explicit, depth)?;
        return Ok(Elem {
            tag,
            vr,
            value: start..end,
            next: end,
        });
    }
    let end = start
        .checked_add(len as usize)
        .filter(|e| *e <= b.len())
        .ok_or_else(trunc)?;
    Ok(Elem {
        tag,
        vr,
        value: start..end,
        next: end,
    })
}

fn render(vr: &str, v: &[u8]) -> String {
    let text = |v: &[u8]| {
        String::from_utf8_lossy(v)
            .trim_end_matches(['\0', ' '])
            .to_string()
    };
    match vr {
        "AE" | "AS" | "CS" | "DA" | "DS" | "DT" | "IS" | "LO" | "LT" | "PN" | "SH" | "ST"
        | "TM" | "UC" | "UI" | "UR" | "UT" => text(v),
        "US" => v
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]).to_string())
            .collect::<Vec<_>>()
            .join("\\"),
        "UL" => v
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]).to_string())
            .collect::<Vec<_>>()
            .join("\\"),
        "SS" => v
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).to_string())
            .collect::<Vec<_>>()
            .join("\\"),
        "SL" => v
            .chunks_exact(4)
            .map(|c| i32::from_le_bytes([c[0], c[1], c[2], c[3]]).to_string())
            .collect::<Vec<_>>()
            .join("\\"),
        "FL" => v
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]).to_string())
            .collect::<Vec<_>>()
            .join("\\"),
        "FD" => v
            .chunks_exact(8)
            .map(|c| f64::from_le_bytes(c.try_into().expect("8 bytes")).to_string())
            .collect::<Vec<_>>()
            .join("\\"),
        // implicit VR: show printable short values as text
        "??" if v.len() <= 64 && v.iter().all(|c| (0x20..0x7f).contains(c) || *c == 0) => text(v),
        _ if v.len() <= 16 => v.iter().map(|c| format!("{c:02x}")).collect(),
        _ => format!("blake3:{}", &blake3::hash(v).to_hex()[..16]),
    }
}

impl FormatAdapter for Dicom {
    fn id(&self) -> &'static str {
        "dicom"
    }
    fn version(&self) -> u32 {
        1
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["dcm", "dicom"]
    }
    fn detect(&self, path: &Path, head: &[u8]) -> Detection {
        let magic = head.get(128..132) == Some(b"DICM");
        Detection {
            confidence: match (self.extensions().contains(&ext_of(path).as_str()), magic) {
                (_, true) => 95,
                (true, false) => 20,
                _ => 0,
            },
        }
    }
    fn default_policy(&self) -> Policy {
        Policy::Store
    }
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError> {
        let b = read_all(input, limits)?;
        if b.get(128..132) != Some(b"DICM") {
            return Err(AdapterError::Parse(
                "no DICM marker at byte 128; not a Part 10 DICOM file".into(),
            ));
        }
        let (mut pos, mut tags, mut pixel, mut ts) =
            (132usize, serde_json::Map::new(), None, String::new());
        let mut explicit = true;
        let mut in_meta = true;
        while pos < b.len() {
            if in_meta && u16le(&b, pos)? != 2 {
                in_meta = false;
                match ts.as_str() {
                    "1.2.840.10008.1.2" => explicit = false,
                    "1.2.840.10008.1.2.2" | "1.2.840.10008.1.2.1.99" => {
                        return Err(AdapterError::Parse(format!(
                            "transfer syntax {ts} is not supported"
                        )))
                    }
                    _ => {}
                }
            }
            let e = element(&b, pos, explicit || in_meta, 0)?;
            pos = e.next;
            let v = &b[e.value.clone()];
            if e.tag == 0x7FE0_0010 {
                pixel = Some(blake3::hash(v).to_hex()[..16].to_string());
                continue;
            }
            if e.tag == 0x0002_0010 {
                ts = render("UI", v);
            }
            if e.tag >> 16 == 0xFFFE {
                continue;
            }
            if tags.len() >= 20_000 {
                return Err(AdapterError::TooLarge(
                    "more than 20,000 DICOM elements".into(),
                ));
            }
            let key = format!("({:04X},{:04X})", e.tag >> 16, e.tag & 0xFFFF);
            let name = NAMES.iter().find(|(t, _)| *t == e.tag).map(|(_, n)| *n);
            let vr = if e.vr == "SQ" || b[e.value.clone()].starts_with(&[0xFE, 0xFF]) {
                "SQ".to_string()
            } else {
                e.vr.clone()
            };
            let value = if vr == "SQ" {
                format!("sequence blake3:{}", &blake3::hash(v).to_hex()[..16])
            } else {
                render(&vr, v)
            };
            tags.insert(key, json!({"vr": vr, "name": name, "value": value}));
        }
        let frames = tags
            .get("(0028,0008)")
            .and_then(|t| t["value"].as_str())
            .and_then(|s| s.trim().parse::<u32>().ok())
            .unwrap_or(1);
        Ok(json!({"tags": tags, "pixel_hash": pixel, "frames": frames, "transfer_syntax": ts}))
    }
    fn diff(
        &self,
        a: &Canonical,
        b: &Canonical,
        opts: &DiffOptions,
    ) -> Result<ChangeSet, AdapterError> {
        let mut cs = ChangeSet::new("dicom", 1, opts);
        let (ta, tb) = (
            a["tags"].as_object().cloned().unwrap_or_default(),
            b["tags"].as_object().cloned().unwrap_or_default(),
        );
        let val = |t: &Value| t["value"].as_str().unwrap_or("").to_string();
        let label = |t: &Value| t["name"].as_str().map(String::from);
        for (k, x) in &ta {
            match tb.get(k) {
                None => {
                    let mut c = Change::new(Op::Remove, "tag", k.clone()).before(val(x));
                    c.label = label(x);
                    cs.push(c);
                }
                Some(y) if val(x) != val(y) => {
                    let mut c = Change::new(Op::Modify, "tag", k.clone())
                        .before(val(x))
                        .after(val(y));
                    c.label = label(y);
                    cs.push(c);
                }
                _ => {}
            }
        }
        for (k, y) in tb.iter().filter(|(k, _)| !ta.contains_key(*k)) {
            let mut c = Change::new(Op::Add, "tag", k.clone()).after(val(y));
            c.label = label(y);
            cs.push(c);
        }
        if a["pixel_hash"] != b["pixel_hash"] {
            cs.push(
                Change::new(Op::Modify, "pixel_data", "(7FE0,0010)")
                    .before(format!(
                        "blake3:{}",
                        a["pixel_hash"].as_str().unwrap_or("none")
                    ))
                    .after(format!(
                        "blake3:{}",
                        b["pixel_hash"].as_str().unwrap_or("none")
                    )),
            );
        }
        Ok(cs)
    }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, Value> {
        BTreeMap::from([
            ("frames".to_string(), c["frames"].clone()),
            (
                "elements".to_string(),
                json!(c["tags"].as_object().map_or(0, |t| t.len())),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(tag: (u16, u16), vr: &str, v: &[u8]) -> Vec<u8> {
        let mut out = [tag.0.to_le_bytes(), tag.1.to_le_bytes()].concat();
        out.extend(vr.bytes());
        let mut v = v.to_vec();
        if v.len() % 2 == 1 {
            v.push(if vr == "UI" { 0 } else { b' ' });
        }
        if LONG_VR.contains(&vr) {
            out.extend([0, 0]);
            out.extend((v.len() as u32).to_le_bytes());
        } else {
            out.extend((v.len() as u16).to_le_bytes());
        }
        out.extend(v);
        out
    }
    /// Synthetic, de-identified file: explicit VR little endian.
    fn file(name: &str, pixels: &[u8]) -> Vec<u8> {
        let mut f = vec![0u8; 128];
        f.extend(b"DICM");
        f.extend(el((2, 0x10), "UI", b"1.2.840.10008.1.2.1"));
        f.extend(el((8, 0x60), "CS", b"CT"));
        f.extend(el((0x10, 0x10), "PN", name.as_bytes()));
        // a sequence of undefined length with one item, to test skipping
        f.extend([
            0x08, 0x00, 0x15, 0x11, b'S', b'Q', 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFE, 0xFF, 0x00,
            0xE0, 0xFF, 0xFF, 0xFF, 0xFF,
        ]);
        f.extend(el((8, 0x50), "SH", b"ACC1"));
        f.extend([
            0xFE, 0xFF, 0x0D, 0xE0, 0, 0, 0, 0, 0xFE, 0xFF, 0xDD, 0xE0, 0, 0, 0, 0,
        ]);
        f.extend(el((0x28, 0x10), "US", &64u16.to_le_bytes()));
        f.extend(el((0x7FE0, 0x10), "OW", pixels));
        f
    }
    fn ex(b: &[u8]) -> Canonical {
        Dicom.extract(&mut &b[..], &Limits::default()).unwrap()
    }

    #[test]
    fn patient_name_change_is_a_tag_change() {
        let a = file("DOE^JANE", &[1, 2, 3, 4]);
        let b = file("ROE^JOHN", &[1, 2, 3, 4]);
        let cs = Dicom
            .diff(&ex(&a), &ex(&b), &DiffOptions::default())
            .unwrap();
        assert_eq!(cs.changes.len(), 1, "{cs:?}");
        assert_eq!(
            (
                cs.changes[0].locator.as_str(),
                cs.changes[0].label.as_deref(),
                cs.changes[0].before.as_deref(),
                cs.changes[0].after.as_deref()
            ),
            (
                "(0010,0010)",
                Some("PatientName"),
                Some("DOE^JANE"),
                Some("ROE^JOHN")
            )
        );
        let c = file("DOE^JANE", &[9, 9, 9, 9]);
        let cs = Dicom
            .diff(&ex(&a), &ex(&c), &DiffOptions::default())
            .unwrap();
        assert_eq!(cs.changes[0].kind, "pixel_data");
    }

    #[test]
    fn truncated_and_foreign_files_are_errors() {
        let a = file("X", &[1, 2]);
        assert!(Dicom
            .extract(&mut &a[..a.len() - 3], &Limits::default())
            .is_err());
        assert!(Dicom
            .extract(&mut &b"hello"[..], &Limits::default())
            .is_err());
    }
}

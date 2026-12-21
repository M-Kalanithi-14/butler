//! FastCDC (2020), whole-file and zip-aware chunking (SPEC §7).
use fastcdc::v2020::StreamCDC;
use std::io::{self, Read, Seek, SeekFrom};

pub const MIN: u32 = 16 * 1024;
pub const AVG: u32 = 64 * 1024;
pub const MAX: u32 = 256 * 1024;

/// Chunking parameters recorded in the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Params {
    pub algo: &'static str,
    pub min: u32,
    pub avg: u32,
    pub max: u32,
}

/// Cut `r` (exactly `size` bytes long) into chunks and pass each to `f` in order.
/// Streams: memory stays near `MAX` whatever the file size (SPEC N3).
/// Files under `AVG` bytes are one chunk (`whole`); empty files give no chunk.
pub fn chunk_reader<R: Read>(
    r: R,
    size: u64,
    mut f: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Params> {
    if size < AVG as u64 {
        let mut buf = Vec::with_capacity(size as usize);
        r.take(size).read_to_end(&mut buf)?;
        if !buf.is_empty() {
            f(&buf)?;
        }
        return Ok(Params {
            algo: "whole",
            min: size as u32,
            avg: size as u32,
            max: size as u32,
        });
    }
    for c in StreamCDC::new(r, MIN as usize, AVG as usize, MAX as usize) {
        let c = c.map_err(|e| io::Error::other(e.to_string()))?;
        f(&c.data)?;
    }
    Ok(Params {
        algo: "fastcdc2020",
        min: MIN,
        avg: AVG,
        max: MAX,
    })
}

/// Chunker choice (attribute `chunker`, SPEC §7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Auto,
    FastCdc,
    ZipAware,
    Whole,
}

impl Mode {
    pub fn parse(s: Option<&str>) -> Mode {
        match s {
            Some("fastcdc") => Mode::FastCdc,
            Some("zip-aware") => Mode::ZipAware,
            Some("whole") => Mode::Whole,
            _ => Mode::Auto,
        }
    }
}

/// shortcut: `whole` keeps the file in memory, so above this size it becomes fastcdc.
const WHOLE_LIMIT: u64 = 256 << 20;

/// Cut a seekable input. `Auto` and `ZipAware` use zip boundaries when `r` starts with a valid ZIP;
/// a bad ZIP never fails the commit: the default chunker runs instead (SPEC §7.2).
pub fn chunk_file<R: Read + Seek>(
    mut r: R,
    size: u64,
    mode: Mode,
    mut f: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<Params> {
    if mode == Mode::Whole && size <= WHOLE_LIMIT {
        let mut buf = Vec::with_capacity(size as usize);
        (&mut r).take(size).read_to_end(&mut buf)?;
        if !buf.is_empty() {
            f(&buf)?;
        }
        return Ok(Params {
            algo: "whole",
            min: size as u32,
            avg: size as u32,
            max: size as u32,
        });
    }
    if matches!(mode, Mode::Auto | Mode::ZipAware) {
        if let Some(cuts) = zip_cuts(&mut r, size)? {
            for w in cuts.windows(2) {
                r.seek(SeekFrom::Start(w[0]))?;
                segment(&mut r, w[1] - w[0], &mut f)?;
            }
            return Ok(Params {
                algo: "zip-aware-v1",
                min: MIN,
                avg: AVG,
                max: MAX,
            });
        }
    }
    r.seek(SeekFrom::Start(0))?;
    if mode == Mode::FastCdc {
        // forced: no "whole" shortcut for small files
        for c in StreamCDC::new(r, MIN as usize, AVG as usize, MAX as usize) {
            f(&c.map_err(|e| io::Error::other(e.to_string()))?.data)?;
        }
        return Ok(Params {
            algo: "fastcdc2020",
            min: MIN,
            avg: AVG,
            max: MAX,
        });
    }
    chunk_reader(r, size, f)
}

/// One zip segment: a single chunk, or FastCDC when it is larger than `MAX`.
fn segment<R: Read>(
    r: &mut R,
    len: u64,
    f: &mut impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if len <= MAX as u64 {
        let mut buf = vec![0u8; len as usize];
        r.read_exact(&mut buf)?;
        if !buf.is_empty() {
            f(&buf)?;
        }
        return Ok(());
    }
    for c in StreamCDC::new(r.take(len), MIN as usize, AVG as usize, MAX as usize) {
        f(&c.map_err(|e| io::Error::other(e.to_string()))?.data)?;
    }
    Ok(())
}

fn le16(b: &[u8], i: usize) -> usize {
    u16::from_le_bytes([b[i], b[i + 1]]) as usize
}
fn le32(b: &[u8], i: usize) -> u64 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as u64
}

/// Boundary offsets (first is 0, last is `size`), or `None` when the file is not a plain ZIP.
/// Reads only the central directory and four bytes at each local header. No decompression.
/// shortcut: ZIP64 archives use the default chunker; add ZIP64 parsing when large OOXML files appear.
fn zip_cuts<R: Read + Seek>(r: &mut R, size: u64) -> io::Result<Option<Vec<u64>>> {
    const MAX_CD: u64 = 64 << 20;
    if size < 22 {
        return Ok(None);
    }
    let mut sig = [0u8; 4];
    r.seek(SeekFrom::Start(0))?;
    r.read_exact(&mut sig)?;
    if &sig != b"PK\x03\x04" {
        return Ok(None);
    }
    let tail_len = size.min(22 + 65535);
    let mut tail = vec![0u8; tail_len as usize];
    r.seek(SeekFrom::Start(size - tail_len))?;
    r.read_exact(&mut tail)?;
    let Some(e) = (0..=tail.len() - 22)
        .rev()
        .find(|&i| &tail[i..i + 4] == b"PK\x05\x06")
    else {
        return Ok(None);
    };
    let (n, cd_size, cd_off) = (
        le16(&tail, e + 10),
        le32(&tail, e + 12),
        le32(&tail, e + 16),
    );
    if n == 0xFFFF
        || cd_size == 0xFFFF_FFFF
        || cd_off == 0xFFFF_FFFF
        || cd_size > MAX_CD
        || cd_off + cd_size > size - tail_len + e as u64
    {
        return Ok(None);
    }
    let mut cd = vec![0u8; cd_size as usize];
    r.seek(SeekFrom::Start(cd_off))?;
    r.read_exact(&mut cd)?;
    let (mut cuts, mut i) = (vec![0u64, cd_off], 0usize);
    for _ in 0..n {
        if i + 46 > cd.len() || &cd[i..i + 4] != b"PK\x01\x02" {
            return Ok(None);
        }
        let off = le32(&cd, i + 42);
        if off >= cd_off {
            return Ok(None);
        }
        r.seek(SeekFrom::Start(off))?;
        r.read_exact(&mut sig)?;
        if &sig != b"PK\x03\x04" {
            return Ok(None);
        }
        cuts.push(off);
        i += 46 + le16(&cd, i + 28) + le16(&cd, i + 30) + le16(&cd, i + 32);
    }
    cuts.push(size);
    cuts.sort_unstable();
    cuts.dedup();
    Ok(Some(cuts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cut(data: &[u8]) -> Vec<Vec<u8>> {
        let mut v = vec![];
        chunk_reader(data, data.len() as u64, |c| {
            v.push(c.to_vec());
            Ok(())
        })
        .unwrap();
        v
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]
        #[test]
        fn concat_of_chunks_is_input(len in 0usize..(2 << 20), seed in any::<u64>()) {
            let mut s = seed | 1;
            let data: Vec<u8> = (0..len).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s as u8 }).collect();
            let chunks = cut(&data);
            prop_assert_eq!(chunks.concat(), data.clone());
            prop_assert_eq!(chunks, cut(&data)); // deterministic
        }
    }

    #[test]
    fn large_input_round_trip_and_bounds() {
        let mut s = 88172645463325252u64;
        let data: Vec<u8> = (0..8 * 1024 * 1024)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                s as u8
            })
            .collect();
        let chunks = cut(&data);
        assert_eq!(chunks.concat(), data);
        let (last, rest) = chunks.split_last().unwrap();
        assert!(rest
            .iter()
            .all(|c| (MIN as usize..=MAX as usize).contains(&c.len())));
        assert!(last.len() <= MAX as usize);
    }

    #[test]
    fn small_and_empty() {
        assert!(cut(b"").is_empty());
        assert_eq!(cut(b"abc"), vec![b"abc".to_vec()]);
    }

    fn build_zip(entries: &[(&str, Vec<u8>)]) -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (n, d) in entries {
            z.start_file(
                *n,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }
    fn rnd(seed: u64, len: usize) -> Vec<u8> {
        let mut s = seed | 1;
        (0..len)
            .map(|_| {
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                s as u8
            })
            .collect()
    }
    fn zcut(data: &[u8], mode: Mode) -> (Vec<Vec<u8>>, &'static str) {
        let mut v = vec![];
        let p = chunk_file(std::io::Cursor::new(data), data.len() as u64, mode, |c| {
            v.push(c.to_vec());
            Ok(())
        })
        .unwrap();
        (v, p.algo)
    }

    #[test]
    fn zip_boundaries_and_round_trip() {
        let z = build_zip(&[
            ("a.xml", rnd(1, 1000)),
            ("b.bin", rnd(2, 700_000)),
            ("c.xml", rnd(3, 50)),
        ]);
        let (c, algo) = zcut(&z, Mode::Auto);
        assert_eq!(algo, "zip-aware-v1");
        assert_eq!(c.concat(), z);
        assert!(c.len() >= 4); // 3 entries (b is split) plus the central directory
        assert!(c[0].len() > 30 && &c[0][..4] == b"PK\x03\x04");
        assert_eq!(zcut(&z, Mode::Auto).0, c); // deterministic
    }

    #[test]
    fn unchanged_entries_share_chunks_after_an_edit() {
        let big = rnd(9, 100_000);
        let a = build_zip(&[("doc.xml", rnd(4, 3000)), ("media.png", big.clone())]);
        let b = build_zip(&[("doc.xml", rnd(5, 3100)), ("media.png", big)]);
        let (ca, cb) = (zcut(&a, Mode::Auto).0, zcut(&b, Mode::Auto).0);
        let shared = ca.iter().filter(|c| cb.contains(c)).count();
        assert!(shared >= 1, "media chunk must be shared");
    }

    #[test]
    fn bad_zip_falls_back() {
        let mut z = build_zip(&[("a", rnd(1, 500))]);
        let n = z.len();
        z[n - 6] ^= 0xFF; // corrupt the central directory offset
        let (c, algo) = zcut(&z, Mode::Auto);
        assert_ne!(algo, "zip-aware-v1");
        assert_eq!(c.concat(), z);
        let (c, _) = zcut(b"PK\x03\x04 junk", Mode::ZipAware);
        assert_eq!(c.concat(), b"PK\x03\x04 junk");
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(24))]
        #[test]
        fn zip_round_trip(sizes in proptest::collection::vec(0usize..300_000, 0..6), seed in any::<u64>(), junk in 0usize..4) {
            let entries: Vec<(String, Vec<u8>)> = sizes.iter().enumerate().map(|(i, n)| (format!("e{i}"), rnd(seed.wrapping_add(i as u64), *n))).collect();
            let refs: Vec<(&str, Vec<u8>)> = entries.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
            let mut z = build_zip(&refs);
            z.extend(rnd(seed, junk)); // trailing junk must not break round trip
            for m in [Mode::Auto, Mode::ZipAware, Mode::FastCdc, Mode::Whole] {
                prop_assert_eq!(zcut(&z, m).0.concat(), z.clone());
            }
        }
    }
}

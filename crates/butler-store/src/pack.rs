//! Immutable packs (SPEC §6.5). Pack: `BUTLERPACK`, u32 version, then records `[id 32][flag u8][len u64][payload]`.
//! Index: `BUTLERIDX`, u32 version, u64 count, sorted `(id 32, offset u64, record len u64)`, BLAKE3 of the pack.
use super::*;
use std::io::{BufWriter, Read, Seek, SeekFrom};

const PACK_MAGIC: &[u8] = b"BUTLERPACK";
const IDX_MAGIC: &[u8] = b"BUTLERIDX";
const VERSION: u32 = 1;

/// One open pack index.
#[derive(Debug)]
pub struct PackIdx {
    pub name: String,
    pub pack: PathBuf,
    pub entries: Vec<(ObjectId, u64, u64)>,
    pub checksum: [u8; 32],
}

impl PackIdx {
    /// Read `<dir>/<name>.idx`. A damaged index is an integrity error.
    pub fn load(dir: &Path, name: &str) -> Result<PackIdx> {
        let p = dir.join(format!("{name}.idx"));
        let b = fs::read(&p).map_err(io(&p))?;
        let bad = || Error::Integrity(format!("pack index {} is damaged", p.display()));
        let rest = b.strip_prefix(IDX_MAGIC).ok_or_else(bad)?;
        if rest.len() < 12 + 32 || u32::from_le_bytes(rest[..4].try_into().unwrap()) != VERSION {
            return Err(bad());
        }
        let n = u64::from_le_bytes(rest[4..12].try_into().unwrap()) as usize;
        let body = &rest[12..];
        if body.len()
            != n.checked_mul(48)
                .and_then(|x| x.checked_add(32))
                .ok_or_else(bad)?
        {
            return Err(bad());
        }
        let entries = body[..n * 48]
            .as_chunks::<48>()
            .0
            .iter()
            .map(|c| {
                (
                    ObjectId(c[..32].try_into().unwrap()),
                    u64::from_le_bytes(c[32..40].try_into().unwrap()),
                    u64::from_le_bytes(c[40..48].try_into().unwrap()),
                )
            })
            .collect();
        Ok(PackIdx {
            name: name.to_string(),
            pack: dir.join(format!("{name}.pack")),
            entries,
            checksum: body[n * 48..].try_into().unwrap(),
        })
    }

    fn find(&self, id: &ObjectId) -> Option<(u64, u64)> {
        self.entries
            .binary_search_by(|e| e.0.cmp(id))
            .ok()
            .map(|i| (self.entries[i].1, self.entries[i].2))
    }

    /// Stored bytes (flag + payload) of one object.
    fn read(&self, id: &ObjectId) -> Result<Option<Vec<u8>>> {
        let Some((off, len)) = self.find(id) else {
            return Ok(None);
        };
        let mut f = File::open(&self.pack).map_err(io(&self.pack))?;
        f.seek(SeekFrom::Start(off)).map_err(io(&self.pack))?;
        let mut rec = vec![0u8; len as usize];
        f.read_exact(&mut rec).map_err(io(&self.pack))?;
        if rec.len() < 41 || rec[..32] != id.0 {
            return Err(Error::Integrity(format!(
                "pack {} has a bad record for {id}",
                self.name
            )));
        }
        Ok(Some(
            rec[32..33].iter().chain(&rec[41..]).copied().collect(),
        ))
    }

    /// Re-hash the pack file and compare with the index.
    pub fn verify(&self) -> Result<()> {
        let mut f = File::open(&self.pack).map_err(io(&self.pack))?;
        let mut h = blake3::Hasher::new();
        std::io::copy(&mut f, &mut h).map_err(io(&self.pack))?;
        if *h.finalize().as_bytes() != self.checksum {
            return Err(Error::Integrity(format!(
                "pack {} does not match its index checksum",
                self.name
            )));
        }
        Ok(())
    }
}

/// Names of the packs (those with an index) in `dir`.
pub fn pack_names(dir: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(dir) else {
        return vec![];
    };
    let mut v: Vec<String> = rd
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_suffix(".idx")
                .map(String::from)
        })
        .filter(|n| n.starts_with("pack-") && dir.join(format!("{n}.pack")).is_file())
        .collect();
    v.sort();
    v
}

/// Streams records into a temporary pack, then publishes pack and index under `dir`.
pub struct PackWriter {
    tmp: PathBuf,
    w: BufWriter<File>,
    h: blake3::Hasher,
    pos: u64,
    entries: Vec<(ObjectId, u64, u64)>,
}

impl PackWriter {
    pub fn new(tmp_dir: &Path) -> Result<Self> {
        fs::create_dir_all(tmp_dir).map_err(io(tmp_dir))?;
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = tmp_dir.join(format!("pack-{}-{n}", std::process::id()));
        let w = BufWriter::new(File::create(&tmp).map_err(io(&tmp))?);
        let mut me = PackWriter {
            tmp,
            w,
            h: blake3::Hasher::new(),
            pos: 0,
            entries: vec![],
        };
        let mut head = PACK_MAGIC.to_vec();
        head.extend(VERSION.to_le_bytes());
        me.put(&head)?;
        Ok(me)
    }
    fn put(&mut self, b: &[u8]) -> Result<()> {
        self.h.update(b);
        self.pos += b.len() as u64;
        self.w.write_all(b).map_err(io(&self.tmp))
    }
    /// `stored` is the loose form: flag byte, then payload.
    pub fn add(&mut self, id: ObjectId, stored: &[u8]) -> Result<()> {
        let (flag, payload) = stored
            .split_first()
            .ok_or_else(|| Error::Integrity(format!("object {id} is empty")))?;
        let start = self.pos;
        self.put(&id.0)?;
        self.put(&[*flag])?;
        self.put(&(payload.len() as u64).to_le_bytes())?;
        self.put(payload)?;
        self.entries.push((id, start, self.pos - start));
        Ok(())
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    /// Publish the pack (pack first, index last) and return its name.
    pub fn finish(mut self, dir: &Path) -> Result<String> {
        self.w.flush().map_err(io(&self.tmp))?;
        self.w.get_ref().sync_all().map_err(io(&self.tmp))?;
        let sum = *self.h.finalize().as_bytes();
        let name = format!("pack-{}", &blake3::Hash::from_bytes(sum).to_hex()[..32]);
        fs::create_dir_all(dir).map_err(io(dir))?;
        let dest = dir.join(format!("{name}.pack"));
        if dest.exists() {
            let _ = fs::remove_file(&self.tmp);
        } else {
            crate::retry_busy(|| fs::rename(&self.tmp, &dest)).map_err(io(&dest))?;
        }
        self.entries.sort_by_key(|e| e.0);
        let mut idx = IDX_MAGIC.to_vec();
        idx.extend(VERSION.to_le_bytes());
        idx.extend((self.entries.len() as u64).to_le_bytes());
        for (id, o, l) in &self.entries {
            idx.extend(id.0);
            idx.extend(o.to_le_bytes());
            idx.extend(l.to_le_bytes());
        }
        idx.extend(sum);
        atomic_write(&dir.join("tmp-idx"), &dir.join(format!("{name}.idx")), &idx)?;
        let _ = fs::remove_dir(dir.join("tmp-idx"));
        Ok(name)
    }
}

/// All ids held by the packs of `dir`, for "what does this folder lack" checks.
pub fn ids_in(dir: &Path) -> Result<std::collections::HashSet<ObjectId>> {
    let mut s = std::collections::HashSet::new();
    for n in pack_names(dir) {
        s.extend(PackIdx::load(dir, &n)?.entries.iter().map(|e| e.0));
    }
    Ok(s)
}

/// Lazy cache of the local pack indexes.
#[derive(Debug, Default)]
pub struct PackSet(pub(crate) Mutex<Option<Vec<PackIdx>>>);

impl PackSet {
    pub fn reset(&self) {
        *self.0.lock().unwrap() = None;
    }
    pub(crate) fn with<T>(&self, dir: &Path, f: impl FnOnce(&[PackIdx]) -> T) -> Result<T> {
        let mut g = self.0.lock().unwrap();
        if g.is_none() {
            *g = Some(
                pack_names(dir)
                    .iter()
                    .map(|n| PackIdx::load(dir, n))
                    .collect::<Result<_>>()?,
            );
        }
        Ok(f(g.as_deref().unwrap_or(&[])))
    }
    pub(crate) fn read(&self, dir: &Path, id: &ObjectId) -> Result<Option<Vec<u8>>> {
        let hit = self.with(dir, |ps| {
            ps.iter()
                .find(|p| p.find(id).is_some())
                .map(|p| p.name.clone())
        })?;
        match hit {
            None => Ok(None),
            Some(n) => PackIdx::load(dir, &n)?.read(id),
        }
    }
}

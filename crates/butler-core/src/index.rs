//! Worktree index: a cache that makes `status` fast (SPEC §6.6). Deleting it loses no data.
use super::walk::WFile;
use super::*;
use butler_store::atomic_write;

/// A file whose mtime is this close to the index write time is re-hashed (racy writes, as in Git).
/// 2 s covers coarse file systems.
const RACY_NS: i64 = 2_000_000_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IEntry {
    pub size: u64,
    pub mtime_ns: i64,
    /// BLAKE3 of the file bytes.
    pub content_hash: ObjectId,
    /// Manifest id when known to be stored.
    pub blob: Option<ObjectId>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Index {
    pub v: u32,
    pub written_ns: i64,
    pub entries: BTreeMap<String, IEntry>,
}

impl Index {
    /// A missing or damaged index is just an empty cache.
    pub fn load(store: &Store) -> Index {
        fs::read(store.root.join("index.bin"))
            .ok()
            .and_then(|b| decode(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&mut self, store: &Store) {
        self.v = 1;
        self.written_ns = walk::mtime_ns_now();
        if let Ok(b) = encode(&*self) {
            let _ = atomic_write(&store.root.join("tmp"), &store.root.join("index.bin"), &b);
        }
    }

    /// The cached entry, only when size and mtime match and the entry is not racy.
    pub fn fresh(&self, f: &WFile) -> Option<&IEntry> {
        if f.symlink {
            return None;
        }
        self.entries.get(&f.rel).filter(|e| {
            e.size == f.size && e.mtime_ns == f.mtime_ns && e.mtime_ns + RACY_NS < self.written_ns
        })
    }
}

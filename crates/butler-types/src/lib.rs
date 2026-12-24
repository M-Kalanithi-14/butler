//! Ids, object structs and errors shared by all crates (SPEC §6).
pub use ciborium::Value;
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;

/// 32-byte BLAKE3 digest. Used for object ids and for whole-file content hashes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(pub [u8; 32]);

impl ObjectId {
    /// Id of an object: BLAKE3(`tag` || 0x00 || `bytes`) (SPEC §6.2).
    pub fn of(tag: &str, bytes: &[u8]) -> Self {
        let mut h = blake3::Hasher::new();
        h.update(tag.as_bytes());
        h.update(&[0]);
        h.update(bytes);
        ObjectId(*h.finalize().as_bytes())
    }
    pub fn to_hex(&self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }
    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 64 || !s.is_ascii() {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, o) in out.iter_mut().enumerate() {
            *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
        }
        Some(ObjectId(out))
    }
}
impl fmt::Display for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}
impl fmt::Debug for ObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ObjectId({})", &self.to_hex()[..12])
    }
}
impl Serialize for ObjectId {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}
impl<'de> Deserialize<'de> for ObjectId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct V;
        impl<'de> de::Visitor<'de> for V {
            type Value = ObjectId;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("32 bytes")
            }
            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> std::result::Result<ObjectId, E> {
                <[u8; 32]>::try_from(v)
                    .map(ObjectId)
                    .map_err(|_| E::invalid_length(v.len(), &self))
            }
        }
        d.deserialize_bytes(V)
    }
}

/// Type tags (SPEC §6.2).
pub const TAG_CHUNK: &str = "chunk";
pub const TAG_BLOB: &str = "blob";
pub const TAG_TREE: &str = "tree";
pub const TAG_COMMIT: &str = "commit";
pub const TAG_TAG: &str = "tag";
pub const TAG_PROV: &str = "prov";

/// Id of a raw chunk.
pub fn chunk_id(raw: &[u8]) -> ObjectId {
    ObjectId::of(TAG_CHUNK, raw)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkRef {
    pub id: ObjectId,
    pub len: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChunkingInfo {
    /// "fastcdc2020" | "zip-aware-v1" | "whole"
    pub algo: String,
    pub min: u32,
    pub avg: u32,
    pub max: u32,
}

/// Unknown fields are kept here so a read and re-write loses nothing (SPEC §6.3).
type Extra = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BlobManifest {
    pub v: u32,
    pub size: u64,
    /// BLAKE3 of the whole file bytes (plain, no tag).
    pub content_hash: ObjectId,
    pub chunks: Vec<ChunkRef>,
    pub chunking: ChunkingInfo,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    File,
    Dir,
    Symlink,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeEntry {
    /// One path component, NFC-normalised UTF-8.
    pub name: String,
    pub kind: EntryKind,
    /// BlobManifest id (File, Symlink) or Tree id (Dir).
    pub id: ObjectId,
    pub exec: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    pub v: u32,
    /// Sorted by name, bytewise.
    pub entries: Vec<TreeEntry>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Person {
    pub name: String,
    pub email: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CommitKind {
    Normal,
    Autosave,
    Merge,
    Milestone,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Commit {
    pub v: u32,
    pub tree: ObjectId,
    pub parents: Vec<ObjectId>,
    pub author: Person,
    pub committer: Person,
    /// Unix seconds UTC.
    pub time: i64,
    pub tz_offset_min: i16,
    pub message: String,
    pub kind: CommitKind,
    pub meta: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prov: Option<ObjectId>,
    /// Signature over the id this commit has without it (SPEC §12.5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig: Option<Signature>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// ed25519 signature; key and signature are lower-case hex.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Signature {
    pub alg: String,
    pub key: String,
    pub sig: String,
}

pub const TAG_REVIEW: &str = "review";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Verdict {
    Requested,
    Approved,
    ChangesRequested,
    Comment,
}

/// Review of a commit (SPEC §6.4). `Requested` is added to the spec's three verdicts for `review request`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Review {
    pub v: u32,
    pub target: ObjectId,
    pub reviewer: Person,
    pub time: i64,
    pub verdict: Verdict,
    pub message: String,
    /// Name of the milestone or revision the reviewer named.
    pub subject: String,
    pub comments: Vec<ReviewComment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig: Option<Signature>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReviewComment {
    pub path: Option<String>,
    pub locator: Option<String>,
    pub text: String,
}

/// Annotated tag or milestone (SPEC §6.2). A plain tag is a ref straight to a commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    pub v: u32,
    pub target: ObjectId,
    pub name: String,
    pub tagger: Person,
    pub time: i64,
    pub message: String,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A file as it was when a recorded run read or wrote it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PathVersion {
    pub path: String,
    /// BLAKE3 of the file bytes; equals `BlobManifest::content_hash` of that version.
    pub content_hash: ObjectId,
    pub size: u64,
}

/// What `butler run` records (SPEC §6.4, §13.5).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProvRecord {
    pub v: u32,
    pub command: Vec<String>,
    /// Working directory, relative to the repository root ("." for the root).
    pub cwd: String,
    pub exit_code: i32,
    pub started: i64,
    pub ended: i64,
    pub inputs: Vec<PathVersion>,
    pub outputs: Vec<PathVersion>,
    pub env: BTreeMap<String, String>,
    pub tool_versions: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// How a change of the folder that did not finish is waiting (see `Error::Stopped`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StopState {
    /// Stopped part-way; `butler recover` puts the folder back.
    Stopped,
    /// It had finished; only its record is left over.
    Finished,
    /// The record is cut or unreadable text; only `butler recover --discard` goes on.
    Damaged,
    /// The record is held by another program right now; try again.
    Locked,
}

/// Errors. Every message says what failed, where, and a next step (SPEC N12).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    User(String),
    /// A command is refused because an earlier change of the folder is waiting. `state` is for programs,
    /// `text` for people.
    #[error("{text}")]
    Stopped { state: StopState, text: String },
    #[error("ref {name} changed while updating it; run the command again")]
    RefConflict { name: String },
    #[error("another Butler command is working on this folder ({0}); wait a moment and try again")]
    RepoLocked(String),
    #[error("integrity error: {0}; run `butler fsck --full` to find damaged objects")]
    Integrity(String),
    #[error("refused by policy: {0}")]
    Policy(String),
    /// A merge stopped on conflicts. The message lists them and the next steps.
    #[error("{0}")]
    Conflict(String),
    #[error("I/O error at {path}: {source}; check the path and permissions")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("internal error: {0}; please report this")]
    Internal(String),
}

impl Error {
    /// CLI exit code (SPEC §13.1).
    pub fn exit_code(&self) -> i32 {
        match self {
            Error::User(_) | Error::Stopped { .. } => 1,
            Error::RefConflict { .. } | Error::RepoLocked(_) | Error::Conflict(_) => 2,
            Error::Integrity(_) => 3,
            Error::Policy(_) => 4,
            Error::Io { .. } | Error::Internal(_) => 5,
        }
    }
    pub fn io(path: impl AsRef<std::path::Path>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.as_ref().display().to_string(),
            source,
        }
    }
}
pub type Result<T> = std::result::Result<T, Error>;

fn canon(v: Value) -> Value {
    match v {
        Value::Map(m) => {
            let mut m: Vec<(Vec<u8>, Value, Value)> = m
                .into_iter()
                .map(|(k, v)| {
                    let k = canon(k);
                    (raw(&k), k, canon(v))
                })
                .collect();
            m.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Map(m.into_iter().map(|(_, k, v)| (k, v)).collect())
        }
        Value::Array(a) => Value::Array(a.into_iter().map(canon).collect()),
        Value::Tag(t, b) => Value::Tag(t, Box::new(canon(*b))),
        o => o,
    }
}
fn raw(v: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    // Writing a Value into a Vec cannot fail.
    ciborium::into_writer(v, &mut out).expect("encode to Vec");
    out
}

/// Deterministic CBOR: map keys sorted bytewise, definite lengths, shortest integers (SPEC §6.3).
pub fn encode<T: Serialize>(obj: &T) -> Result<Vec<u8>> {
    let v = Value::serialized(obj).map_err(|e| Error::Internal(format!("encode: {e}")))?;
    Ok(raw(&canon(v)))
}

pub fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T> {
    ciborium::from_reader(bytes).map_err(|e| Error::Integrity(format!("cannot decode object: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rt<T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug>(o: T) {
        let a = encode(&o).unwrap();
        let back: T = decode(&a).unwrap();
        assert_eq!(o, back);
        assert_eq!(a, encode(&back).unwrap());
    }
    fn person() -> Person {
        Person {
            name: "A".into(),
            email: "a@b".into(),
        }
    }

    #[test]
    fn deterministic_encoding_every_object_type() {
        let id = ObjectId::of("x", b"y");
        let mut extra = Extra::new();
        extra.insert("zzz".into(), Value::Integer(7.into()));
        extra.insert("aaa".into(), Value::Text("keep".into()));
        rt(BlobManifest {
            v: 1,
            size: 3,
            content_hash: id,
            chunks: vec![ChunkRef { id, len: 3 }],
            chunking: ChunkingInfo {
                algo: "whole".into(),
                min: 1,
                avg: 2,
                max: 3,
            },
            extra: extra.clone(),
        });
        let e = TreeEntry {
            name: "n".into(),
            kind: EntryKind::File,
            id,
            exec: false,
            format: None,
            extra: Extra::new(),
        };
        rt(e.clone());
        rt(Tree {
            v: 1,
            entries: vec![e],
            extra: extra.clone(),
        });
        let mut meta = BTreeMap::new();
        meta.insert("reason".to_string(), Value::Text("r".into()));
        meta.insert("a".to_string(), Value::Integer(1.into()));
        rt(Commit {
            v: 1,
            tree: id,
            parents: vec![id],
            author: person(),
            committer: person(),
            time: 5,
            tz_offset_min: 330,
            message: "m".into(),
            kind: CommitKind::Normal,
            meta,
            prov: None,
            sig: None,
            extra,
        });
    }

    #[test]
    fn unknown_fields_survive_rewrite() {
        let mut m = Value::serialized(&Tree {
            v: 1,
            entries: vec![],
            extra: Extra::new(),
        })
        .unwrap();
        if let Value::Map(m) = &mut m {
            m.push((Value::Text("future".into()), Value::Text("x".into())));
        }
        let bytes = raw(&m);
        let t: Tree = decode(&bytes).unwrap();
        assert!(t.extra.contains_key("future"));
        assert!(encode(&t).unwrap().windows(6).any(|w| w == b"future"));
    }

    #[test]
    fn id_hex_round_trip() {
        let id = ObjectId::of("chunk", b"abc");
        assert_eq!(ObjectId::from_hex(&id.to_hex()), Some(id));
        assert_eq!(id, chunk_id(b"abc"));
    }
}

# All-in-one Version Control (`butler`) — Build Specification

| Field | Value |
|---|---|
| Document | SPEC.md (source of truth for the coding agent) |
| Version | 1.0 |
| Date | 2026-12-19 |
| Owner | MK |
| Status | Approved for build, milestone by milestone |
| Language of this spec | Simplified technical English, British spelling |
| Key words | MUST, MUST NOT, SHOULD, MAY as in RFC 2119 |

---

## 0. How to use this spec with a coding agent

### 0.1 Rules for the agent

1. Read this whole file before you write code.
2. Build one milestone at a time, in the order of §14. Do not start a milestone before the previous one passes all its acceptance tests.
3. For each milestone, make a branch `m<N>-<slug>` from `main`. Merge to `main` only when CI is green. (The local repository starts on `master`; create `main` from the first commit and use `main` from then on.)
4. Write tests first, or with the code. A milestone is complete only when every acceptance test in §14 for it passes in CI on Windows and Linux.
5. Do not change the on-disk format (§6) without a new ADR in `docs/adr/` and a format version increase.
6. Do not add a dependency with a GPL, AGPL or LGPL licence to any crate in `crates/`. Such tools MAY be used only by external adapters (§8.6).
7. Before you add a crate, check its latest version and maintenance status (`cargo search`, crates.io, the repository). Do not trust version numbers from memory. This spec names crates but does not pin versions.
8. After each milestone, update `CLAUDE.md` with the build, lint and test commands, including the command for one test. Update `CHANGELOG.md` with what is done and what is open.
9. If this spec is ambiguous or wrong, stop. Write the question in `docs/OPEN_QUESTIONS.md` and pick the safest option that keeps data byte-identical. Record the choice.
10. User-level `graphify` rules apply once a `graphify-out/` directory exists: run `graphify query "<question>"` before raw grep, and `graphify update .` after code changes.

### 0.2 Kick-off prompt (paste into the harness)

```text
Read SPEC.md in full. Then do milestone M0 from §14 exactly.
Follow the rules in §0.1. Stop when M0's acceptance tests pass in CI,
update CLAUDE.md and CHANGELOG.md, and report what you did and any
open questions. Do not start M1.
```

For later milestones, replace `M0` with the next milestone ID.

---

## 1. Purpose and scope

### 1.1 Problem

A student project (engineering or medical) contains many file types: Word, PowerPoint, Excel, PDF, CAD/BIM, simulation projects (ETAP, HOMER), MATLAB/Simulink, code, notebooks, datasets, images, DICOM. Today each family needs a different tool: Git for code, OneDrive/SharePoint for Office files, a vault for CAD. Nothing gives one history for the whole project with meaningful change views per format.

### 1.2 Product goal

`butler` is a single version-control engine for every file in a project folder. It MUST:

1. Store every file type and restore any version byte-identically.
2. Keep one project-wide history: atomic snapshots of all files.
3. Show meaningful changes where a format adapter exists (text, CSV, JSON, notebooks, DOCX, XLSX, PPTX, PDF, images, DICOM headers, and more through plug-ins).
4. Lock files that cannot be merged (CAD, simulation projects, presentations) so two people do not edit them at once.
5. Store large binary files efficiently with content-defined chunking and deduplication.
6. Record provenance: which command, script and inputs made which outputs.
7. Work offline, on Windows first, with no server.
8. Be usable by students who do not program (CLI in v1 with JSON output, desktop GUI in a later milestone).

### 1.3 Non-goals (v1)

- Semantic merge of DOCX, PPTX, XLSX, CAD, DICOM or simulation files. These use locking.
- Reading proprietary formats directly (RVT, ETAP, HOMER). Use export proxies (§8.7).
- Live co-authoring. OneDrive/Google Docs stay the tool for that; `butler` records finished states.
- A hosted multi-tenant server. v1 remotes are folders (§10).
- Full Git compatibility of the on-disk format. A Git export is in M12.
- Claims of regulatory compliance (21 CFR Part 11, ICH GCP, DPDP). The clinical profile (§12) gives controls that help; each institution validates its own system.

### 1.4 Users

| User | Needs |
|---|---|
| Student (primary) | Save versions, see what changed, go back, do not lose work. Little or no command-line skill. |
| Supervisor | See milestones and changes, comment, approve. |
| Co-student | Work on the same project without overwriting each other. |
| Coding agent / scripts | Stable CLI with `--json` output and exit codes. |

---

## 2. Glossary

| Term | Meaning |
|---|---|
| Repository | A working folder plus its `.butler/` directory. |
| Working tree | The user's files in the repository folder. |
| Object | An immutable record in the object store, addressed by its hash. |
| Chunk | A piece of file content, cut by the chunker. |
| Blob manifest | An object that lists the chunks of one file version. |
| Tree | An object that lists the entries of one directory. |
| Commit | An object that points to a root tree, its parents and metadata. |
| Ref | A named pointer to a commit (branch, tag, milestone). |
| Adapter | A component that understands one file format: detect, extract, diff, optional merge and preview. |
| Canonical form | The normalised, format-aware representation an adapter extracts from a file version, used for diffs. It is a cache, never the stored truth. |
| ChangeSet | The structured diff between two canonical forms (§8.3). |
| Policy | For a path: `merge`, `lock` or `store` (§9). |
| Proxy | An exported file (CSV, IFC, PDF report) that stands in for an unreadable source file in diffs (§8.7). |
| Remote | Another location that holds a copy of the object store and refs (§10). |

---

## 3. Architecture overview

```text
+---------------------------------------------------------------+
|  butler-cli (binary `butler`)        butler-gui (Tauri, M11)        |
+-------------------------------+-------------------------------+
|                butler-core (library, public API)                |
|  repo | worktree scan | commit | refs | log | restore | merge |
+-------+-----------+-----------+-----------+-------------------+
| store | chunker   | adapters  | policy    | prov  | remote    |
| (CAS, | (FastCDC, | (trait,   | (attrs,   | (run, | (folder,  |
| packs)| zip-aware)| built-in, | locks)    | PROV) | later     |
|       |           | external) |           |       | HTTP)     |
+-------+-----------+-----------+-----------+-------+-----------+
|  Filesystem: .butler/objects, .butler/refs, .butler/cache, ...      |
+---------------------------------------------------------------+
```

Design principles:

1. Bytes are the truth. Adapters only read stored bytes to make views. A bug in an adapter MUST NOT corrupt or change stored data.
2. Everything immutable is content-addressed. Only refs, the lock table and caches change.
3. Every write is crash-safe: write to a temporary file, flush, `fsync`, then atomic rename.
4. The core does no network I/O. Remotes are folders in v1.
5. The core is one static binary. External adapters are optional programs.

---

## 4. Technology decisions

### 4.1 Language

The core and CLI MUST be in Rust (stable toolchain, edition 2021 or later). Reason: memory use stays low and predictable with large files, chunking and hashing run near C speed on all cores, and the result is one binary for Windows, Linux and macOS. ADR-0001 records this choice.

External adapters MAY be in any language (Python is expected for IFC). They talk to the core through the protocol in §8.6.

### 4.2 Candidate crates (verify before use, see §0.1 rule 7)

| Need | Candidate crates | Notes |
|---|---|---|
| CLI parsing | `clap` (derive) | |
| Errors | `thiserror` (libraries), `anyhow` (binary only) | No `unwrap`/`expect` in library code except proven invariants with a comment. |
| Logging | `tracing`, `tracing-subscriber` | Log to stderr; `--verbose` levels. |
| Hashing | `blake3` | 32-byte digests. |
| Chunking | `fastcdc` (v2020 algorithm) | Own implementation allowed if the crate does not fit; then property-test it. |
| Compression | `zstd` | |
| Serialisation | `serde`, `ciborium` (CBOR) for objects; `serde_json` for CLI output; `toml` for config | Object encoding MUST be deterministic (§6.3). |
| Text diff | `similar` | Line and word diff, Myers or patience. |
| Three-way text merge | `diffy` or own implementation on `similar` | |
| CSV | `csv` | |
| ZIP (OOXML) | `zip` | Read only in core. |
| XML | `quick-xml` | No DTD or external entity processing. |
| XLSX values | `calamine` and/or direct XML parsing | Formulas need direct XML parsing of `sheetN.xml`. |
| PDF text | external `pdftotext` (Poppler) if present; optional pure-Rust crate (`lopdf`/`pdf-extract`) | Licence check required. |
| Images | `image`, `kamadak-exif`, a perceptual-hash crate (for example `image_hasher`) | |
| DICOM | `dicom-object` (dicom-rs) | |
| Notebooks | `serde_json` | nbformat v4. |
| File watching | `notify` (+ debouncer) | M9. |
| Parallelism | `rayon` | |
| Ignore matching | `ignore` or `globset` | |
| Signing | `ed25519-dalek` | M10. |
| GUI | `tauri` (v2) | M11. |
| Tests | `proptest`, `insta` (snapshot), `assert_cmd`, `predicates`, `tempfile`, `criterion` | |
| Licence audit | `cargo-deny` | In CI. |

---

## 5. Repository layout (source code)

```text
/
├── Cargo.toml                  # workspace
├── rust-toolchain.toml
├── deny.toml                   # cargo-deny licence and advisory policy
├── SPEC.md                     # this file
├── CLAUDE.md
├── README.md
├── LICENSE-*                   # MIT OR Apache-2.0 (§17 Q1)
├── crates/
│   ├── butler-types/             # ids, object structs, errors shared by all
│   ├── butler-store/             # object store, packs, index, refs, locks (local)
│   ├── butler-chunker/           # FastCDC + zip-aware boundaries
│   ├── butler-adapters/          # FormatAdapter trait, registry, built-in adapters
│   ├── butler-adapter-proto/     # external adapter protocol (types + client)
│   ├── butler-policy/            # .butlerattributes, .butlerignore, policy resolution
│   ├── butler-core/              # repository API: scan, commit, log, diff, restore, merge
│   ├── butler-remote/            # folder remote (M7), trait for later transports
│   ├── butler-prov/              # `run` capture, PROV-O / RO-Crate export (M8)
│   ├── butler-cli/               # binary `butler`
│   └── butler-gui/               # Tauri app (M11)
├── adapters-external/
│   └── ifc/                    # Python reference adapter (M5)
├── tests/
│   ├── fixtures/               # small sample files, generated where possible
│   └── e2e/                    # CLI end-to-end tests
├── benches/
└── docs/
    ├── adr/                    # ADR-0001 ...
    ├── FORMAT.md               # on-disk format reference (kept in sync with §6)
    ├── ADAPTER_PROTOCOL.md     # kept in sync with §8.6
    └── OPEN_QUESTIONS.md
```

Dependency direction: `types` ← `chunker`, `store`, `policy`, `adapter-proto` ← `adapters` ← `core` ← `remote`, `prov` ← `cli`, `gui`. No cycles.

---

## 6. On-disk format (format version 1)

### 6.1 Repository directory

```text
<worktree>/
└── .butler/
    ├── FORMAT              # text: "butler-repo 1\n"
    ├── config.toml         # repository config (§11)
    ├── HEAD                # text: "ref: refs/branches/main\n" or a commit id
    ├── refs/
    │   ├── branches/<name>     # text: commit id + "\n"
    │   ├── tags/<name>
    │   ├── milestones/<name>
    │   └── remotes/<remote>/<name>
    ├── objects/
    │   ├── loose/<aa>/<rest>   # zstd-compressed object, name = hex id
    │   └── packs/
    │       ├── pack-<id>.pack
    │       └── pack-<id>.idx
    ├── index.bin           # worktree scan cache (§6.6)
    ├── locks.json          # local view of locks (§9.3)
    ├── logs/
    │   ├── refs.log        # append-only ref update log (§6.7)
    │   └── audit.log       # append-only, hash-chained (clinical profile, §12)
    ├── cache/
    │   └── canonical/<adapter>/<version>/<blob-id>   # adapter extraction cache
    ├── tmp/                # temp files for atomic writes
    └── repo.lock           # held during write operations (§6.8)
```

### 6.2 Identifiers

- `ObjectId` = BLAKE3 hash (32 bytes) of `type_tag || 0x00 || encoded_object_bytes`. Display: lowercase hex, 64 characters. CLI accepts unique prefixes of at least 8 characters.
- `type_tag` is one ASCII word: `chunk`, `blob`, `tree`, `commit`, `tag`, `review`, `prov`.
- A chunk's id is `BLAKE3("chunk" || 0x00 || raw_chunk_bytes)` over uncompressed bytes.

### 6.3 Object encoding

- All non-chunk objects are CBOR with deterministic encoding: map keys sorted bytewise, no indefinite lengths, integers in shortest form. Add a test that encodes, decodes and re-encodes each type and checks the bytes are equal.
- Every object has field `v` (object schema version, starts at 1).
- Unknown fields MUST be preserved on read and re-write (forward compatibility).

### 6.4 Object types

```rust
// Pseudocode. Field names are the CBOR keys.
struct BlobManifest {
    v: u32,
    size: u64,                  // total bytes
    content_hash: [u8; 32],     // BLAKE3 of the whole file bytes (plain, no tag)
    chunks: Vec<ChunkRef>,      // in order; concatenation == file bytes
    chunking: ChunkingInfo,     // algorithm id + parameters used
}
struct ChunkRef { id: ObjectId, len: u32 }
struct ChunkingInfo { algo: String /* "fastcdc2020" | "zip-aware-v1" | "whole" */, min: u32, avg: u32, max: u32 }

struct Tree {
    v: u32,
    entries: Vec<TreeEntry>,    // sorted by name, bytewise on UTF-8
}
struct TreeEntry {
    name: String,               // one path component, NFC-normalised UTF-8
    kind: EntryKind,            // File | Dir | Symlink
    id: ObjectId,               // BlobManifest or Tree
    exec: bool,                 // executable bit (POSIX); false on Windows
    format: Option<String>,     // adapter id detected at commit, informative only
}

struct Commit {
    v: u32,
    tree: ObjectId,
    parents: Vec<ObjectId>,     // 0 (root), 1, or 2 (merge)
    author: Person,             // name, email
    committer: Person,
    time: i64,                  // Unix seconds UTC
    tz_offset_min: i16,         // local offset at commit time
    message: String,
    kind: CommitKind,           // Normal | Autosave | Merge | Milestone
    meta: BTreeMap<String, Value>, // e.g. "reason", "device", "butler_version"
    prov: Option<ObjectId>,     // ProvRecord (M8)
    sig: Option<Signature>,     // M10
}

struct Tag { v: u32, target: ObjectId, name: String, tagger: Person, time: i64, message: String, sig: Option<Signature> }

struct Review { v: u32, target: ObjectId, reviewer: Person, time: i64,
                verdict: Verdict /* Approved | ChangesRequested | Comment */,
                comments: Vec<ReviewComment>, sig: Option<Signature> }   // M10
struct ReviewComment { path: Option<String>, locator: Option<String>, text: String }

struct ProvRecord { v: u32, command: Vec<String>, cwd: String, exit_code: i32,
                    started: i64, ended: i64, inputs: Vec<PathVersion>,
                    outputs: Vec<PathVersion>, env: BTreeMap<String,String> /* allow-listed */,
                    tool_versions: BTreeMap<String,String> }               // M8
```

### 6.5 Chunk storage and packs

- New objects are written loose first (`objects/loose/aa/rest`), each zstd-compressed with level 3. If compression saves less than 5 %, store with a one-byte flag "raw". Format: `[flag u8][payload]`.
- `butler gc` and `butler push` write packs. A pack is an append-only file: header `BUTLERPACK`, format version `u32`, then records `[id 32][flag u8][len u64][payload]`. The `.idx` holds sorted `(id, offset, len)` for binary search, plus a BLAKE3 checksum of the pack.
- Packs are immutable once closed. This makes them safe to place in a cloud-synced folder (§10).
- Read path: loose first, then pack indexes (cache all `.idx` files in memory, memory-map packs).

### 6.6 Worktree index (`index.bin`)

A cache to make `status` fast. For each tracked path: size, mtime (ns), inode/file id where available, and BlobManifest id. If size and mtime match, the file is treated as unchanged without hashing. On Windows, mtime resolution and "racy" writes MUST be handled as Git does: an entry whose mtime is not older than the index write time is re-hashed. The index is a cache: deleting it MUST NOT lose data.

### 6.7 Ref updates

- Each ref is a small text file. Update = write `tmp/` file, `fsync`, rename over the ref, `fsync` the directory where the OS allows.
- Compare-and-swap: an update states the expected old value. If the ref changed, the update fails with `RefConflict`.
- Each update appends one line to `logs/refs.log`: `<time> <ref> <old> <new> <user> <command>`.

### 6.8 Concurrency inside one repository

- Write operations take `repo.lock` (an OS file lock plus a pid/host file). A second writer waits up to 10 s, then fails with a clear message. Read operations do not take the lock.
- A stale lock (process no longer alive on the same host) MAY be broken with `butler unlock-repo --force`.

### 6.9 Format evolution

- `FORMAT` holds the repository format version. A binary that sees a higher major version MUST refuse to write and MUST print an upgrade message.
- Any change to §6 needs an ADR, a version increase, and a migration command if it is not backward compatible.

---

## 7. Chunking

### 7.1 Default chunker

- Algorithm: FastCDC (2020 variant) with normalised chunking.
- Parameters: min 16 KiB, average 64 KiB, max 256 KiB.
- Files smaller than 64 KiB are stored as one chunk (`algo = "whole"`).
- Chunk ids are hashes of raw bytes, so identical chunks across files and versions are stored once.

### 7.2 Zip-aware chunker (OOXML and other ZIP containers)

DOCX, XLSX, PPTX, VSDX and similar files are ZIP archives. A small edit changes some compressed entries but often leaves other entries byte-identical. Plain CDC finds some of this. The zip-aware chunker finds more:

1. Parse the ZIP local file headers and the central directory (read only; do not decompress for chunking).
2. Put a forced chunk boundary at the start of each local file header and at the start of the central directory.
3. Inside an entry larger than the max chunk size, apply FastCDC.
4. Concatenation of the chunks MUST equal the original bytes. Restore is plain concatenation, so restore is always byte-identical.
5. If the ZIP structure is invalid, fall back to the default chunker. Never fail a commit because of a bad ZIP.

Apply the zip-aware chunker to files whose first bytes are `PK\x03\x04` and whose policy allows it (default: on).

### 7.3 Chunker acceptance requirements

- Property test: for random byte arrays (0 B to 8 MiB) and random ZIP files, `concat(chunk(x)) == x`.
- Determinism: the same input gives the same chunk ids on every OS and run.
- Benchmark: chunk and hash throughput of at least 300 MB/s on one modern laptop core for random data (record the actual number in `CHANGELOG.md`; this is a target, not a gate).
- Dedup benchmark (M4): on a fixture series of 10 successive saves of a DOCX and an XLSX with small edits, record stored bytes for: whole-file storage, default CDC, zip-aware CDC. Target: zip-aware stores at least 3× less than whole-file storage. Record results; do not fail CI on this.

---

## 8. Format adapters

### 8.1 Responsibilities

An adapter turns stored bytes into views. It MUST NOT change stored bytes. Adapters give:

1. `detect` — does this file belong to the format, and with what confidence.
2. `extract` — make a canonical form for diffs (cached).
3. `diff` — make a ChangeSet between two canonical forms.
4. `merge` — optional three-way merge that returns new file bytes.
5. `preview` — optional text, HTML or PNG preview.
6. `metadata` — key facts for `log`, search and the GUI.

### 8.2 Rust trait

```rust
pub struct Detection { pub confidence: u8 /* 0..=100 */ }

pub enum Policy { Merge, Lock, Store }

pub struct Limits {
    pub max_input_bytes: u64,        // default 2 GiB
    pub max_uncompressed_bytes: u64, // ZIP bomb guard, default 1 GiB
    pub max_zip_entries: u32,        // default 10_000
    pub max_xml_depth: u32,          // default 256
    pub timeout: Duration,           // default 60 s per extract
}

pub trait FormatAdapter: Send + Sync {
    fn id(&self) -> &'static str;                 // e.g. "docx"
    fn version(&self) -> u32;                     // bump when canonical form changes
    fn extensions(&self) -> &'static [&'static str];
    fn detect(&self, path: &Path, head: &[u8]) -> Detection;
    fn default_policy(&self) -> Policy;
    fn extract(&self, input: &mut dyn Read, limits: &Limits) -> Result<Canonical, AdapterError>;
    fn diff(&self, a: &Canonical, b: &Canonical, opts: &DiffOptions) -> Result<ChangeSet, AdapterError>;
    fn merge(&self, _base: &[u8], _ours: &[u8], _theirs: &[u8]) -> Result<MergeOutcome, AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn preview(&self, _c: &Canonical, _kind: PreviewKind) -> Result<Option<Preview>, AdapterError> { Ok(None) }
    fn metadata(&self, c: &Canonical) -> BTreeMap<String, serde_json::Value>;
}

pub enum MergeOutcome {
    Clean(Vec<u8>),
    Conflicted { bytes_with_markers: Option<Vec<u8>>, conflicts: Vec<Conflict> },
}
```

`Canonical` is an adapter-defined, serde-serialisable value stored in `.butler/cache/canonical/`. The cache key is `(adapter id, adapter version, blob id)`. Deleting the cache MUST be safe.

Adapter selection: the attribute `format=<id>` in `.butlerattributes` wins. Otherwise, run `detect` on all adapters whose extensions match, take the highest confidence, then fall back to content sniffing, then to `binary`.

Adapter failure (error, timeout, panic caught at the boundary) MUST NOT fail a commit, checkout or restore. `diff` then falls back to the `binary` adapter view and prints a warning that names the adapter and the error.

### 8.3 ChangeSet (shared JSON schema)

```json
{
  "schema": "butler.changeset/1",
  "path": "thesis/chapter2.docx",
  "adapter": "docx",
  "adapter_version": 1,
  "old": "b3f1...",            
  "new": "9ac0...",
  "summary": { "added": 3, "removed": 1, "modified": 5, "moved": 0 },
  "changes": [
    {
      "op": "modify",                       
      "kind": "paragraph",                  
      "locator": "body/p[12]",              
      "label": "Section 2.3, paragraph 4",  
      "before": "The PV array is rated 180 MW.",
      "after": "The PV array is rated 185 MW.",
      "inline": [ { "op": "delete", "text": "180" }, { "op": "insert", "text": "185" } ]
    }
  ],
  "notes": ["Images in the document are compared by hash only."],
  "truncated": false
}
```

- `op`: `add` | `remove` | `modify` | `move`.
- `kind` and `locator` are adapter-specific. They MUST be stable for the same file content.
- `inline` holds word-level changes for text-like values. It is optional.
- Large diffs: cap at 2,000 changes by default (`--max-changes`), then set `truncated: true`.

Renderers: `text` (terminal, coloured when a TTY), `json` (the schema above, one JSON object per file, newline-delimited), `html` (self-contained page, M5).

### 8.4 Built-in adapters and their canonical forms

| Adapter id | Files | Canonical form | Diff granularity | Merge | Default policy | Milestone |
|---|---|---|---|---|---|---|
| `text` | Detected UTF-8/UTF-16 text; `.txt .md .py .m .tex .bib .R .c .rs .js .ts .json5 .yaml .toml .ini .sql` and more | Lines (normalise CRLF for diff only) | Line + word | Yes, three-way with conflict markers | merge | M3 |
| `csv` | `.csv .tsv` | Header + rows; key column(s) from attribute `key=col1,col2`, else row number | Row and cell (`row=17,col=Load_kW`) | Yes, row-level when keyed; else as text | merge | M3 |
| `json` | `.json` | Parsed value tree | JSON Pointer paths | Yes, structural when no overlap; else text | merge | M3 |
| `ipynb` | `.ipynb` | Cells: type, source, outputs summary (text outputs, image hashes), metadata minus volatile keys (execution_count by option) | Cell add/remove/move/modify; source line diff | Yes, cell-level; conflicts on same cell | merge | M3 |
| `docx` | `.docx .docm .dotx` | Ordered blocks: headings (with level), paragraphs (text with run formatting flags bold/italic/underline as optional detail), tables (cell text grid), images (part name + hash), comments, footnotes, tracked changes present (yes/no), core properties | Block level + word inline | No | lock | M4 |
| `xlsx` | `.xlsx .xlsm .xltx` | Per sheet: map of cell ref → {value, formula, type}; shared strings resolved; defined names; sheet list and order; charts as part hash | Cell level (`Sheet1!B4`), formula vs value change marked separately; sheet add/remove/rename | No | lock | M4 |
| `pptx` | `.pptx .pptm .potx` | Slides in order: slide id, title, text frames, notes text, images (hash), layout name | Slide add/remove/move; text change per shape | No | lock | M4 |
| `pdf` | `.pdf` | Page count, metadata, per-page text (external `pdftotext -layout` if found, else pure-Rust extractor, else none) | Page-level text diff | No | store | M5 |
| `image` | `.png .jpg .jpeg .tif .tiff .bmp .gif .webp` | Dimensions, colour type, EXIF subset, perceptual hash (64-bit), BLAKE3 | Metadata diff + perceptual distance; HTML preview side by side | No | store | M5 |
| `dicom` | `.dcm`, DICOM magic at offset 128 | Header tags (tag, VR, value; long values hashed), pixel data hash, frame count | Tag-level diff; pixel "changed/unchanged" | No | store | M5 |
| `binary` | Fallback for all | Size, BLAKE3, chunk list | "Changed", size delta, % chunks reused | No | store | M1 |

Detailed adapter rules:

- `docx`: read `word/document.xml`, `word/styles.xml` (to map styles to heading levels), `word/numbering.xml` (list labels optional), `word/comments.xml`, `word/footnotes.xml`, `docProps/core.xml`. Ignore `w:rsid*` attributes, `w:proofErr`, bookmarks and other volatile markup. Join runs into paragraph text. Locator: `body/p[<index>]`, plus `label` from the nearest heading. Use a paragraph alignment step (LCS on paragraph text hashes, then pair similar paragraphs with similarity ≥ 0.6) so an edited paragraph shows as `modify`, not `remove` + `add`.
- `xlsx`: parse `xl/workbook.xml` for sheet names and order, `xl/sharedStrings.xml`, each `xl/worksheets/sheetN.xml`. Record formula text (`<f>`) and cached value (`<v>`) separately. A change of cached value only, with the same formula, is `kind = "value_recalc"` and is hidden by default (`--show-recalc` shows it). Do not evaluate formulas.
- `pptx`: parse `ppt/presentation.xml` for slide order (`sldIdLst`), each `ppt/slides/slideN.xml` for shapes and text, `ppt/notesSlides/`. Match slides between versions by slide id, then by title similarity.
- `ipynb`: by default ignore `execution_count`, cell ids when nbformat < 4.5, and output metadata timestamps.
- `csv`: detect delimiter and encoding (UTF-8 with or without BOM, then Windows-1252 fallback with a warning).
- For all ZIP-based adapters, apply `Limits` (ZIP bomb guard). Reject entries with `..` or absolute paths (read only, but still check).

### 8.5 Adapter test requirements

- Each built-in adapter has fixtures in `tests/fixtures/<adapter>/` with at least: a base file, an edited file with a known change, an unchanged re-save (where the producing app adds volatile changes), and a corrupt file.
- Generate DOCX/XLSX/PPTX fixtures in a build script or test helper with a Rust writer crate (for example `rust_xlsxwriter`, `docx-rs`) or with minimal hand-written OOXML. Also include at least one real file saved by Microsoft Office (small, no personal data) per format, committed once.
- Snapshot-test ChangeSets with `insta`.
- The "unchanged re-save" fixture MUST give an empty or `notes`-only ChangeSet.
- The corrupt fixture MUST give `AdapterError`, and the CLI MUST fall back to `binary` without a crash.

### 8.6 External adapter protocol (M5)

External adapters let other languages add formats (IFC via IfcOpenShell, DWG via LibreDWG, vendor tools).

Discovery: an adapter is a manifest file `butler-adapter.toml` in `.butler/adapters/<id>/` (repository) or in the user config directory (`%APPDATA%\butler\adapters\<id>\` on Windows, `~/.config/butler/adapters/<id>/` elsewhere).

```toml
id = "ifc"
version = 1
protocol = 1
extensions = ["ifc"]
command = ["python", "-m", "butler_ifc"]   # argv, no shell
default_policy = "lock"
capabilities = ["extract", "diff", "metadata"]
timeout_secs = 120
```

Trust: a repository adapter does not run until the user approves it once with `butler adapters trust <id>`. The approval stores the manifest hash in user config. A changed manifest needs approval again. Reason: a cloned repository must not run code without consent.

Transport: one process per request. The core writes one JSON request to stdin and reads one JSON response from stdout. stderr is logged. The process gets file content through a temporary file path (read-only copy in `.butler/tmp/`), not through stdin, so large files work.

```json
// request
{ "protocol": 1, "op": "extract", "adapter": "ifc", "input_path": ".../tmp/abc.ifc", "limits": { "timeout_secs": 120 } }
// response
{ "protocol": 1, "ok": true, "canonical": { ... any JSON ... } }

// request
{ "protocol": 1, "op": "diff", "a": { ...canonical... }, "b": { ...canonical... }, "options": { "max_changes": 2000 } }
// response
{ "protocol": 1, "ok": true, "changeset": { ...butler.changeset/1... } }

// error response
{ "protocol": 1, "ok": false, "error": { "code": "parse_error", "message": "..." } }
```

The core validates every response against the schema. An invalid response is an adapter error (fallback to `binary`).

Reference external adapter (M5): `adapters-external/ifc/` in Python with IfcOpenShell. Canonical form: entities keyed by `GlobalId` with type, name and a property-set summary. Diff: entity add/remove/modify by GlobalId.

### 8.7 Export proxies for unreadable formats

For RVT, DWG (until an adapter exists), ETAP, HOMER, SolidWorks and similar files, the user declares proxies:

```text
# .butlerattributes
*.homer            policy=lock  proxy=exports/homer/{stem}*.csv
models/*.rvt       policy=lock  proxy=exports/ifc/{stem}.ifc,exports/schedules/{stem}*.csv
etap/*.oti         policy=lock  proxy=exports/etap/*.pdf
```

Behaviour:

1. At commit, if a source file changed and its proxies did not change in the same commit, or a proxy is older (mtime) than its source, print a warning: `models/plant.rvt changed but exports/ifc/plant.ifc was not updated`. With `require_proxies = true` in config, refuse the commit unless `--allow-stale-proxy` is given.
2. `butler diff` on the source shows the binary view, then the proxies' ChangeSets under the heading "via proxy".
3. `{stem}` is the source file name without extension. Globs are relative to the repository root.

### 8.8 Volatile-change filter

Many apps re-save files with no visible change (new revision ids, timestamps). After extraction, if the canonical forms are equal, `status` MUST show the file as `touched` (bytes changed, content same), not `modified`. `commit` still stores it by default; config `skip_touched = true` skips touched files.

---

## 9. Policies, attributes, ignore rules and locking

### 9.1 `.butlerattributes`

Git-attributes-like syntax: a glob pattern, then `key=value` or bare `key` (true) or `-key` (false) tokens. Later lines win. Keys:

| Key | Values | Meaning |
|---|---|---|
| `policy` | `merge` \| `lock` \| `store` | Overrides the adapter default. |
| `format` | adapter id | Force an adapter. |
| `chunker` | `auto` \| `fastcdc` \| `zip-aware` \| `whole` | Chunking choice. |
| `key` | column list | Key columns for `csv`. |
| `proxy` | glob list | Export proxies (§8.7). |
| `diff` | `-diff` | Do not show content diffs (for example private files). |
| `phi` | `true` | Path may hold personal data; clinical gate applies (§12). |

### 9.2 Ignore rules

The folders of other version control systems (`.git`, `.hg`, `.svn`, at any depth, also `.git` as a file) are never read, saved, written or removed, like `.butler/`. `.butlerignore` cannot change that. Versions from before this rule can hold them; no command writes them to a folder.

`.butlerignore` uses gitignore syntax. Built-in defaults (always on unless negated):

```text
.butler/
~$*
*.tmp
.~lock.*#
Thumbs.db
desktop.ini
.DS_Store
*.dwl
*.dwl2
*.bak
*.[0-9][0-9][0-9][0-9].rvt
*.[0-9][0-9][0-9][0-9].rfa
.ipynb_checkpoints/
__pycache__/
*.pyc
slprj/
*.asv
*.autosave
```

`butler status --ignored` lists ignored files.

### 9.3 Locking

Purpose: stop two people editing one unmergeable file at the same time.

- A lock record: `{ path, owner (name, email, device id), time, branch, note }`.
- Local repository: `butler lock <path>` writes the record to `locks.json`. With a remote configured, the lock MUST also be written to the remote's lock table (§10.4) and the command fails if another owner holds it there.
- Files with policy `lock` that are not locked by the current user are set read-only in the working tree after checkout, pull and unlock (Windows read-only attribute, POSIX mode). `butler lock` makes the file writable. This matches the Git LFS "lockable" model.
- `commit` of a changed `lock`-policy file without a lock held by the user: warning by default; refusal when `enforce_locks = true`.
- `butler unlock <path>` releases. `butler unlock --force <path>` releases another user's lock and records this in `refs.log` and the remote lock history.
- `butler locks` lists locks (local and remote).

---

## 10. Remotes (M7)

### 10.1 Model

v1 supports one transport: a folder remote. The folder can be a USB disk, a network share or a folder inside OneDrive/Google Drive/Dropbox. The folder holds:

```text
<remote>/
├── FORMAT                         # "butler-remote 1\n"
├── packs/pack-<id>.pack, .idx     # immutable, append-only set
├── refs/<device-id>/<ref path>    # refs written only by that device
├── locks/<path-hash>.json         # one file per lock (§10.4)
└── locks-history/<time>-<path-hash>-<device>.json
```

### 10.2 Why per-device refs

Cloud sync tools do not give atomic compare-and-swap. Two devices writing the same ref file make a conflict copy. Rule: a device writes only under `refs/<its device-id>/`. Packs are new immutable files with unique names, so sync never conflicts on them. Each device reads all devices' refs and computes the state.

### 10.3 Commands

- `butler remote add <name> <folder>`; `butler remote list`; `butler remote remove <name>`.
- `butler push [<remote>] [<branch>]`: write a pack with objects the remote lacks (compute via the remote's pack indexes), then write the device's ref file.
- `butler pull [<remote>] [<branch>]`: read new packs and all devices' refs for the branch. If exactly one device's tip is ahead and contains ours, fast-forward. If tips diverge, run merge (§13).
- `butler clone <folder> <dest>`: new repository from a remote.
- Device id: random 128-bit id made at `init`/`clone`, stored in `.butler/config.toml`, shown with `butler whoami`.

### 10.4 Locks on a folder remote

- Lock file name: BLAKE3 of the normalised path (hex, first 32 chars) + `.json`.
- Acquire: create the file with exclusive-create (`O_EXCL` / `CREATE_NEW`). If it exists, read the owner and fail. Then wait 5 s, re-read, and confirm the owner is still the current device (guards against sync races). If not, report a race and do not hold the lock.
- Release: delete the file and write a history record.
- Document clearly in the CLI help that cloud-folder locks are advisory, because sync is eventually consistent.

### 10.5 Safety warning

If the repository's `.butler/` directory (not the remote) is inside a cloud-synced folder, `init`, `status` and `commit` MUST warn once per day. Detect with the `OneDrive`, `OneDriveCommercial` and `OneDriveConsumer` environment variables, and known path parts (`Dropbox`, `Google Drive`, `My Drive`, `iCloud Drive`).

### 10.6 Later transports (out of scope for v1)

Define a `Transport` trait in `butler-remote` so that an HTTP server transport and a Git export transport can be added later without core changes.

---

## 11. Configuration

`.butler/config.toml` (repository) overrides the user config (`%APPDATA%\butler\config.toml` / `~/.config/butler/config.toml`).

```toml
[user]
name = "MK"
email = "mk@example.org"

[core]
device_id = "generated"
skip_touched = false
autosave = false            # M9

[commit]
require_message = true
require_proxies = false
enforce_locks = false

[diff]
max_changes = 2000
show_recalc = false

[profile]
name = "default"            # "default" | "clinical" (§12)

[remote.supervisor_share]
path = "D:/OneDrive/Shared/ThesisRemote"

[adapters]
pdftotext = "auto"          # "auto" | path | "off"; user config only: a repository must not choose a program (§8.6)
```

`butler config get|set|list` edits config. Unknown keys produce a warning, not an error.

---

## 12. Clinical profile (M10)

Enabled with `profile.name = "clinical"`. It gives controls that help with audit-trail rules. It does not make the system compliant on its own; state this in the docs and in `butler profile show`.

1. Reason for change: every commit needs `--reason "<text>"` (stored in `meta.reason`), minimum 10 characters.
2. No history rewrite: commands that move a branch backwards (`reset --hard` to an older commit, `branch --force`, amend of a pushed commit) are refused.
3. Append-only audit log: `logs/audit.log`, one JSON line per event (commit, ref change, lock, unlock, restore, export, config change), each line with `prev_hash` = BLAKE3 of the previous line. `butler audit verify` checks the chain.
4. De-identification gate: before commit, check files with `phi` attribute or DICOM format.
   - DICOM: refuse if any of these tags are present and non-empty: (0010,0010) PatientName, (0010,0020) PatientID, (0010,0030) PatientBirthDate, (0010,1040) PatientAddress, (0010,2154) PatientTelephoneNumbers, (0008,0080) InstitutionName, (0008,0090) ReferringPhysicianName, (0008,1050) PerformingPhysicianName, (0010,1000) OtherPatientIDs. The list is configurable; the default MUST NOT be weaker than this.
   - CSV: refuse if a header matches the configurable denylist (default: `name, patient_name, mrn, uhid, aadhaar, phone, mobile, address, email, dob, date_of_birth`, case-insensitive, also with spaces instead of underscores).
   - Override only with `--deid-override "<justification>"`, which is logged in the audit log.
5. Signed commits and reviews: ed25519 keys made with `butler keys generate`; private key stored in the user config directory with OS file permissions restricted; signature over the commit's object id. `butler verify <rev>` checks.
6. Data residency note: `butler remote add` warns when a remote path looks like a consumer cloud folder in clinical profile.

---

## 13. Core operations and CLI

### 13.1 General CLI rules

- Binary name: `butler`. Subcommand style.
- Every command accepts `--json`. In JSON mode, stdout holds exactly one JSON document (or NDJSON for streams, stated per command); human text goes nowhere; warnings go into a `warnings` array.
- Exit codes: `0` success; `1` user error (bad arguments, not a repository); `2` conflict (merge conflict, lock held, ref conflict); `3` integrity error (corrupt object); `4` refused by policy (clinical gate, lock enforcement); `5` internal error.
- `--repo <path>` selects a repository; default: search upward from the current directory for `.butler/`.
- Paths in output use `/` as separator on all OSes, relative to the repository root.
- Colour only on a TTY and when `NO_COLOR` is not set.
- Help text for each command has one short example.

### 13.2 Commands

| Command | Behaviour | Milestone |
|---|---|---|
| `butler init [path]` | Make `.butler/`, default config, branch `main`. Warn if inside a cloud folder. | M1 |
| `butler status [--ignored] [--touched]` | Show added, modified, touched, deleted, renamed (exact content match), locked, conflicted files. Uses index cache and parallel hashing. | M2 |
| `butler commit -m <msg> [paths...] [--all]` | No staging area. Default: commit all changes. With paths: commit only those paths (others stay changed). Store new chunks, manifests, trees; write commit; move branch. Print commit id and summary. | M1 (paths in M2) |
| `butler log [--path p] [-n N] [--graph]` | History, newest first. With `--path`, only commits that change that path (follow exact renames). | M1 |
| `butler show <rev>` | Commit metadata and per-file change summary. | M1 |
| `butler diff [<rev-a> [<rev-b>]] [-- paths] [--format text\|json\|html] [--stat]` | Default: working tree vs HEAD. Uses adapters. | M3 (text/csv/json/ipynb), M4 (OOXML), M5 (others) |
| `butler restore <path>... [--rev <rev>] [--to <dest>]` | Write file(s) from a revision; default to HEAD. `--to` writes a copy elsewhere and does not touch the working tree. Byte-identical. Refuses to overwrite a changed file without `--force`. | M1 |
| `butler branch [list\|create\|delete\|rename]` | Branch management. | M6 |
| `butler switch <branch> [--create]` | Change branch; refuses with uncommitted changes unless `--carry` (only when no path overlap) | M6 |
| `butler merge <branch>` | Three-way merge (§13.4). | M6 |
| `butler milestone <name> [-m msg]` | Annotated tag in `refs/milestones/`; shown highlighted in `log`. | M6 |
| `butler tag ...` | Plain tags. | M6 |
| `butler lock\|unlock\|locks` | §9.3. | M7 |
| `butler remote\|push\|pull\|clone` | §10. | M7 |
| `butler whoami` | Name, email, device id. | M7 |
| `butler run [--input p]... [--output p]... -- <command...>` | Provenance capture (§13.5). | M8 |
| `butler export prov <rev> [--format jsonld\|ttl]` | W3C PROV-O export. | M8 |
| `butler export rocrate <rev> --to <dir>` | RO-Crate folder with files and `ro-crate-metadata.json` for Zenodo/OSF. | M8 |
| `butler watch [--interval s]` | Autosave commits on a hidden ref `refs/autosave/<branch>` after a quiet period (default 60 s) with no open Office lock files (`~$*`). | M9 |
| `butler squash-autosave --to <milestone>` | Turn autosaves into one normal commit. | M9 |
| `butler fsck [--full]` | Check refs, objects, manifests; `--full` re-hashes all chunks. | M1 (basic), M7 (packs) |
| `butler gc [--dry-run]` | Pack loose objects; remove unreachable objects older than 14 days (never in clinical profile without `--i-understand`). | M7 |
| `butler adapters list\|test <file>\|trust <id>` | Show adapters; run detect/extract on one file; approve external adapters. | M3 / M5 |
| `butler config ...` | §11. | M2 |
| `butler review request\|approve\|comment\|list` | Review objects (§6.4) for supervisor workflow. | M10 |
| `butler keys generate\|show`, `butler verify <rev>` | Signing. | M10 |
| `butler audit verify` | Clinical profile. | M10 |
| `butler export git <dest>` | Write a Git repository with the same history; large files as Git LFS pointer files plus an LFS object folder. | M12 |

### 13.3 Commit algorithm

1. Take `repo.lock`.
2. Scan the working tree (respect ignore rules), in parallel. For each file: if the index says unchanged, reuse its manifest id; else read the file, chunk, hash, write missing chunks, build and write the manifest.
3. Files open and changing during the scan: if size or mtime changes between start and end of reading, re-read once; if it changes again, skip the file with a warning ("file is being written").
4. Apply gates: lock enforcement, proxy check, clinical gate.
5. Build trees bottom-up; write only new trees.
6. Write the commit; compare-and-swap the branch ref; write `refs.log` (and `audit.log` in clinical profile).
7. Update the index. Release the lock.
8. Crash at any step before 6 leaves only unreachable objects (removed by `gc`), never a broken ref.

### 13.4 Merge

1. Find the merge base (lowest common ancestor; for criss-cross, pick the one with the latest time and print a note).
2. For each path, compare base, ours and theirs by manifest id:
   - Same on both sides, or changed on one side only: take that side.
   - Changed on both sides with policy `merge`: call the adapter's `merge`. `Clean` → take the bytes. `Conflicted` → write the version with markers if the adapter gives one, else write `ours` and keep `theirs` as `<name>.theirs.<ext>` beside it; mark the path conflicted.
   - Changed on both sides with policy `lock` or `store`: keep `ours` in place, write `<name>.theirs.<ext>` and `<name>.base.<ext>` beside it, mark conflicted. Print: "Open both files, combine by hand (for example Word Compare/Combine), then run `butler resolve <path>`."
   - Delete/modify conflicts: keep the modified file, mark conflicted.
3. Conflicts are listed in `.butler/MERGE_STATE.json`. `butler resolve <path>` marks one resolved (and removes the `.theirs/.base` helper files after confirmation). `butler merge --abort` restores the pre-merge state. `butler commit` refuses while conflicts remain.
4. A merge commit has two parents and `kind = Merge`.

### 13.5 Provenance capture (`butler run`)

1. Record working-tree state (manifest ids) before the command.
2. Run the command (argv, no shell unless `--shell`), stream its output.
3. Record exit code, start and end time, working directory, allow-listed environment variables (`PATH` excluded; `CONDA_DEFAULT_ENV`, `VIRTUAL_ENV`, `PYTHONHASHSEED` included), and tool versions when detectable (`python --version` if argv[0] is python, and so on).
4. Detect outputs = files added or changed by the run. Inputs = `--input` paths, plus files read if the OS gives no easy tracing (v1: inputs are only the declared ones; document this limit).
5. Commit with `meta.kind = "run"`, a ProvRecord, and message `run: <command>` unless `-m` is given.
6. `butler rerun <rev>`: re-run the recorded command and report whether outputs are byte-identical.

---

## 14. Milestones and acceptance tests

Each milestone lists deliverables and acceptance tests. Tests are automated unless marked (manual).

### M0 — Scaffold

Deliverables: Cargo workspace with all crates as stubs (§5); `rust-toolchain.toml` (stable); `deny.toml` (allow MIT, Apache-2.0, BSD-2/3, ISC, Zlib, Unicode, MPL-2.0 file-level only; deny GPL family); GitHub Actions CI on `windows-latest` and `ubuntu-latest` (macOS optional) running `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all`, `cargo deny check`; `README.md`; `docs/adr/0001-rust-core.md`; `CHANGELOG.md`; `docs/OPEN_QUESTIONS.md`; `CLAUDE.md` updated.

Acceptance:
- A1: CI green on both OSes.
- A2: `cargo run -p butler-cli -- --version` prints `butler 0.0.x`.

### M1 — Store, commit, log, restore (whole files and FastCDC)

Deliverables: `butler-types`, `butler-chunker` (FastCDC + whole), `butler-store` (loose objects, refs, refs.log, repo lock), `butler-core` (init, commit of all files, log, show, restore, basic fsck), `binary` adapter for `show`.

Acceptance:
- A1: Property test: chunk round trip (§7.3).
- A2: e2e: init, add 50 mixed files (text, 10 MB random binary, nested folders, Unicode names, empty file, empty folder ignored), commit, modify 5, delete 2, commit; `restore --rev <first>` of every file gives BLAKE3-identical bytes.
- A3: Committing an unchanged tree twice creates no new chunk or tree objects (count objects).
- A4: Appending 1 KB to a 50 MB file and committing stores less than 1 MB of new chunk data.
- A5: Kill test: interrupt the process after chunk writes but before the ref update (test hook); repository opens, `fsck` passes, branch points to the previous commit.
- A6: Deterministic encoding test for every object type.
- A7: Windows: paths with spaces, long paths (> 260 chars, enable long-path support), read-only files, and names differing only by case on a case-insensitive filesystem (reported as an error with a clear message at commit).

### M2 — Status, index cache, ignore and attributes, partial commit, config

Acceptance:
- A1: `status` on 10,000 small files with no changes completes in < 1 s (warm cache) on CI Linux; record Windows time in CHANGELOG.md.
- A2: Racy-mtime test: modify a file within the same mtime tick as the index write; `status` detects the change.
- A3: Default ignore patterns hide `~$report.docx`, `.~lock.x.xlsx#`, `model.0001.rvt`, `Thumbs.db`.
- A4: `commit -m msg path/a` commits only `path/a`; other changes remain in `status`.
- A5: Exact rename (same content, new path) shows as `renamed`.
- A6: `--json` output of `status` validates against a JSON Schema in `docs/schemas/status.schema.json`.

### M3 — Adapter framework and text-like adapters; `diff`

Deliverables: `FormatAdapter` trait, registry, canonical cache, ChangeSet schema and renderers (text, json); adapters `text`, `csv`, `json`, `ipynb`; `butler diff`, `butler adapters list|test`.

Acceptance:
- A1: Snapshot tests per adapter (§8.5).
- A2: `csv` with `key=id`: reordering rows gives no changes; editing one cell gives exactly one `modify` with locator `row=id:<v>,col=<name>`.
- A3: `ipynb`: re-running a notebook that changes only `execution_count` gives no changes by default.
- A4: A panicking test adapter does not crash `diff`; fallback to `binary` with a warning.
- A5: `diff --format json` output validates against `docs/schemas/changeset.schema.json`.

### M4 — OOXML: zip-aware chunker, `docx`, `xlsx`, `pptx`

Acceptance:
- A1: Zip-aware round trip property test.
- A2: Dedup benchmark recorded (§7.3).
- A3: DOCX: changing one word in one paragraph gives exactly one `modify` with the word-level inline change; a heading change shows its heading level; adding a table row shows a table change.
- A4: DOCX: a Word re-save with no edits (real fixture) gives `touched`, not `modified`.
- A5: XLSX: editing `Sheet1!B4` from 10 to 12 gives one change with locator `Sheet1!B4`; a formula edit is labelled formula change; recalculated values hidden by default.
- A6: PPTX: moving slide 3 to position 5 gives one `move`; editing a title gives one `modify` on that slide.
- A7: ZIP bomb fixture is rejected by limits within 2 s and does not exhaust memory (> 500 MB RSS fails the test).
- A8 (manual): MK checks diffs on three of his own real files (thesis chapter, load-calculation workbook, review deck) and records findings in CHANGELOG.md.

### M5 — PDF, image, DICOM adapters; external adapter protocol; HTML diff

Acceptance:
- A1: PDF with one changed sentence on page 4 gives a change on page 4 (when `pdftotext` is available; test skipped with a message when not).
- A2: Image: re-encoding a JPEG at the same size gives small perceptual distance and `kind = "pixels_similar"`; a cropped image gives a dimension change.
- A3: DICOM: changing PatientName in a de-identified test file gives a tag-level change on (0010,0010). Use only synthetic or public de-identified test data.
- A4: External adapter: a test adapter written in Python returns a valid ChangeSet; a malformed response falls back to `binary`; an untrusted adapter does not run.
- A5: Reference IFC adapter: adding a wall entity shows `add` with its GlobalId (CI job may install IfcOpenShell; mark optional if the package is not available).
- A6: `diff --format html` makes one self-contained HTML file with side-by-side views for docx, xlsx, pptx and images (pptx slide thumbnails optional: only if LibreOffice is found).

### M6 — Branches, switch, merge, milestones, tags

Acceptance:
- A1: Text three-way merge with non-overlapping edits is clean; overlapping edits give conflict markers and exit code 2.
- A2: `ipynb` merge of edits to different cells is clean.
- A3: DOCX changed on both branches gives `.theirs.docx` and `.base.docx` beside the file and a clear message; `resolve` and `commit` complete the merge.
- A4: `merge --abort` restores the exact pre-merge working tree (hash check).
- A5: `log --graph` shows the merge.

### M7 — Locks, folder remote, push/pull/clone, packs, gc

Acceptance:
- A1: Two repositories (two device ids) push and pull through a shared temp folder; histories converge.
- A2: Divergent pushes from two devices lead to a merge on pull.
- A3: Lock race test: two processes acquire the same lock on a folder remote at once; exactly one succeeds after the confirmation wait.
- A4: A file with policy `lock` is read-only after checkout and writable after `lock`.
- A5: Simulated cloud conflict copy (a file `refs/<dev>/main (1)` appears) is ignored with a warning.
- A6: `gc` packs objects; `fsck --full` passes; no reachable object is lost (hash all files before and after).

### M8 — Provenance and research exports

Acceptance:
- A1: `butler run -- python make_fig.py` records the command, exit code, outputs; `rerun` reports identical outputs for a deterministic script.
- A2: `export prov` produces JSON-LD that parses and contains `prov:Activity`, `prov:Entity` (each output), `prov:wasGeneratedBy`, `prov:used`.
- A3: `export rocrate` output passes a basic RO-Crate 1.1 structure check (metadata file present, root dataset, file entities).

### M9 — Watch/autosave and proxy enforcement

Acceptance:
- A1: With `watch` running, editing a file and waiting past the quiet period creates one autosave commit on `refs/autosave/main`; `main` does not move.
- A2: No autosave while a `~$` Office owner file exists for that document.
- A3: `squash-autosave` creates one commit on `main` with the final state.
- A4: Proxy warnings and `require_proxies` refusal behave as §8.7.

### M10 — Review workflow, signing, clinical profile

Acceptance:
- A1: Supervisor flow: `review request <milestone>`, then on another device after pull `review approve <milestone> -m "OK"`; the approval shows in `log` and verifies with `verify`.
- A2: Clinical gate refuses a DICOM with PatientName and a CSV with column `Patient Name`; `--deid-override` works and is logged.
- A3: `audit verify` detects a tampered line.
- A4: History-rewrite commands are refused in clinical profile.

### M11 — Desktop GUI (Tauri)

Scope: open/create repository; status list with icons per format; commit dialog (message, optional reason); timeline (commits, milestones, autosaves collapsed); per-file history; diff viewer that renders ChangeSets (docx paragraphs, xlsx cell table, pptx slide list, image side by side, text); restore a version ("save a copy" and "replace"); lock/unlock buttons; push/pull buttons; review panel. The GUI calls `butler-core` directly (not by shelling out to the CLI).

Acceptance:
- A1: Playwright or Tauri WebDriver smoke test: open fixture repository, see status, open a docx diff, restore a file copy.
- A2 (manual): Usability test with 5 non-programmer students: each completes "save a version, see what changed, go back to last week's version" without help. Record System Usability Scale scores; target mean ≥ 70.
- A3: Idle memory of the GUI < 150 MB on Windows (record).

### M12 — Git export

Acceptance:
- A1: `export git` of the M1 fixture repository gives a Git repository where `git log` shows the same commits (messages, authors, times) and every file checks out byte-identical (with `git lfs` for files above the size threshold, default 1 MB or policy `lock`/`store`).

---

## 15. Non-functional requirements

| ID | Requirement | Target |
|---|---|---|
| N1 | Data integrity | No data loss in kill tests; every read verifies BLAKE3 of chunks; `fsck` finds any flipped bit in an object. |
| N2 | Restore fidelity | 100 % byte-identical restore for all files in all tests. |
| N3 | Memory | Commit of a 5 GB file uses < 300 MB RSS (streaming). |
| N4 | Status speed | < 1 s for 10,000 unchanged files (warm). |
| N5 | Commit throughput | ≥ 150 MB/s for new data on a 4-core laptop SSD (record; target). |
| N6 | Platform | Windows 10/11 x64 first; Linux x64; macOS arm64 best effort. |
| N7 | Offline | All features except push/pull work with no network; push/pull to a local folder work with no network. |
| N8 | Security | No network in core; external adapters need trust; ZIP/XML limits; no path traversal on restore (reject `..`, absolute paths, Windows reserved names `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, and trailing dots/spaces). |
| N9 | Privacy | No telemetry. Logs never contain file content. |
| N10 | Licence | Core crates use only permissive licences (cargo-deny enforced). |
| N11 | Accessibility (GUI) | Keyboard navigation and screen-reader labels for main actions. |
| N12 | Errors | Every error message says what failed, the path, and one suggested next step. |

---

## 16. Testing strategy

1. Unit tests in each crate.
2. Property tests (`proptest`) for chunker round trip, encoding determinism, tree building, merge of random text edits (merged result contains both non-overlapping edits).
3. Snapshot tests (`insta`) for ChangeSets and CLI text output.
4. End-to-end tests (`assert_cmd`) in `tests/e2e/` that run the binary in temp directories.
5. Fault-injection hooks behind a cargo feature `test-hooks` (crash points in commit, push, lock acquire). Never enabled in release builds.
6. Benchmarks (`criterion`) for chunking, hashing, status, commit. Results go into CHANGELOG.md per milestone.
7. Fixture policy: small files only (< 1 MB each, except one generated large file created at test time). No personal data. DICOM fixtures synthetic or from public de-identified sets with a licence note.
8. CI time budget: < 15 min per OS. Mark slow tests `#[ignore]` and run them in a nightly job.

---

## 17. Open questions for MK (do not block M0–M3)

| ID | Question | Default until answered |
|---|---|---|
| Q1 | Licence for the project | ANSWERED 2026-12-21: MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`); was proprietary until 1.0.0. Crates stay `publish = false`. Desktop app is named Alfred; CLI and format stay Butler. |
| Q2 | Final product name | ANSWERED 2026-12-19: Butler. Binary `butler`, crate prefix `butler-`, repo dir `.butler/`. The old working name was `aivc`. |
| Q3 | Hosted server (HTTP transport) after v1? | ANSWERED 2026-12-19: yes, later. Keep the `Transport` trait (§10.6) clean. |
| Q4 | Hindi/Tamil GUI text? | ANSWERED 2026-12-19: yes, both. M11 ships en, hi, ta with i18n keys from the start. |
| Q5 | Which real files can be used for M4-A8 manual checks? | MK picks three. |
| Q6 | Should DWG get a first-party adapter (LibreDWG is GPL, so only as external adapter)? | External adapter later; proxy rules now. |

---

## 18. Risks

| Risk | Effect | Mitigation |
|---|---|---|
| OOXML variants from different apps (Word, LibreOffice, Google Docs export) | Wrong or noisy diffs | Real fixtures from each producer; volatile-markup filter; fallback to binary view. |
| Cloud sync conflicts on the remote folder | Lost ref updates | Per-device refs, immutable packs, conflict-copy detection (§10). |
| Locks on cloud folders are only advisory | Two people edit one CAD file | Confirmation wait, clear warnings, read-only working files. |
| Users keep `.butler/` inside OneDrive | Corruption from partial sync | Warning (§10.5); docs recommend a local folder plus a folder remote in OneDrive. |
| Adapter crates unmaintained or licence change | Build breaks or licence risk | cargo-deny, adapter isolation, external protocol as escape route. |
| Scope creep | Never finishes | Strict milestone order; non-goals in §1.3. |
| Clinical misuse as "compliant" system | Regulatory and ethics risk | Clear statements; no compliance claims; institution validation note. |

---

## 19. Definition of done (per milestone)

1. All acceptance tests for the milestone pass in CI on Windows and Linux.
2. `cargo fmt`, `clippy -D warnings`, `cargo deny` are clean.
3. Public APIs have doc comments; `docs/FORMAT.md` and `docs/ADAPTER_PROTOCOL.md` match the code.
4. `CLAUDE.md` lists exact build, test, single-test and lint commands.
5. `CHANGELOG.md` records what was done, benchmark numbers, known limits and open questions.
6. The agent writes a short report: files changed, decisions taken, questions for MK.

---

## 20. References

1. W. Xia et al., "FastCDC: A Fast and Efficient Content-Defined Chunking Approach for Data Deduplication," USENIX ATC, 2016.
2. BLAKE3 specification, https://github.com/BLAKE3-team/BLAKE3-specs
3. ECMA-376, Office Open XML File Formats.
4. Git LFS file locking design, https://github.com/git-lfs/git-lfs/blob/main/docs/api/locking.md
5. nbdime documentation, https://nbdime.readthedocs.io
6. W3C PROV-O, https://www.w3.org/TR/prov-o/
7. RO-Crate 1.1 specification, https://www.researchobject.org/ro-crate/1.1/
8. DICOM PS3.15 Annex E, Attribute Confidentiality Profiles.
9. 21 CFR 11.10 (controls for closed systems), https://www.law.cornell.edu/cfr/text/21/11.10
10. DataLad handbook, `datalad run`, https://handbook.datalad.org
11. RFC 2119, Key words for use in RFCs to indicate requirement levels.

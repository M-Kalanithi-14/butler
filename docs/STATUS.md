# Status

## M0: Scaffold
- Done: workspace with stub crates, toolchain file, `deny.toml`, CI workflow, README, ADR-0001.
- Local on Windows: fmt, clippy -D warnings, test, deny all pass; `butler --version` prints `butler 0.0.1`.
- CI green on windows-latest and ubuntu-latest (fix: cargo-deny via install-action, the container action is Linux only).
- Open: none for M0.
- Benchmarks: none yet.

## M1: Store, commit, log, restore
- Done: `butler-types` (ids, objects, deterministic CBOR), `butler-chunker` (FastCDC 2020 and whole), `butler-store` (loose objects, refs with compare-and-swap, refs.log, repo lock), `butler-core` (init, commit, log, show, restore, fsck), CLI commands `init commit log show restore fsck` with `--json` and exit codes.
- Acceptance: A1 chunk round trip (proptest), A2 round trip of 50+ mixed files, A3 unchanged tree adds only the commit object, A4 1 KB append to 50 MB stores less than 1 MB, A5 kill before ref update (feature `test-hooks`), A6 deterministic encoding of every object type, A7 spaces, long paths over 260 characters, read-only files, case-only names.
- Known limits: `log --path` does not follow renames yet (M2); `--graph` waits for M6; no ignore rules or partial commit yet (M2); symlinks are stored but not restored on Windows (warning); case-collision check is always on, also on case-sensitive systems; names must be valid Unicode.
- Benchmarks: not recorded yet.

## M2: Status, index cache, ignore, attributes, partial commit, config
- Done: `butler-policy` (`.butlerignore` with built-in defaults, `.butlerattributes` parser and resolver), index cache `.butler/index.bin` (size, mtime, content hash, manifest id; racy window 2 s), `status [--ignored]` with exact-rename detection, `commit [paths...]` (tracked files stay tracked even if ignored), `config get|set|list [--global]` (repository over user config; unknown keys warn), `docs/schemas/status.schema.json`.
- Acceptance: A1 status of 10,000 unchanged files 0.47 s on Windows (limit 1 s asserted on Linux CI), A2 racy mtime, A3 default ignores, A4 partial commit, A5 rename, A6 JSON schema, plus config tests (all in `crates/butler-cli/tests/m2.rs`).
- Known limits: only the root `.butlerignore` is read (no nested ignore files); `status` has no `touched`, `locked` or `conflicted` states yet (M4, M6, M7); `.butlerattributes` is parsed but only used from M3.

## M3: Adapter framework, text-like adapters, `diff`
- Done: `butler-adapters` (FormatAdapter trait, registry with selection order, panic guard, ChangeSet with cap, word-level inline changes; adapters `text`, `csv`, `json`, `ipynb`, `binary`), canonical cache `.butler/cache/canonical/<adapter>/<version>/<content-hash>`, `butler diff [rev-a [rev-b]] [-- paths] [--format text|json] [--stat] [--max-changes N]`, `butler adapters list|test`, `docs/schemas/changeset.schema.json`.
- Acceptance: A1 insta snapshots per adapter (csv, json, ipynb, text), A2 CSV key reorder and one cell edit, A3 notebook re-run, A4 panicking adapter falls back to binary with a warning (`crates/butler-core/tests/panic_adapter.rs`), A5 `diff --format json` validates against the schema (`crates/butler-cli/tests/m3.rs`).
- Known limits: the adapter `timeout` is not enforced (an in-process adapter cannot be stopped; external adapters in M5 get a hard timeout); `diff` of added or deleted files shows one whole-file change, not content; `--format html` waits for M5; the cache key uses the content hash, not the manifest id (same effect); fixtures are generated in tests (no committed corrupt-file fixtures yet); text three-way merge arrives in M6.

## M4: zip-aware chunker, `docx`, `xlsx`, `pptx`
- Done: `chunk_file` with modes auto, fastcdc, zip-aware, whole (attribute `chunker`); zip-aware reads the central directory, cuts at every local header and at the central directory, runs FastCDC inside entries over 256 KiB, and falls back to the default chunker on a bad or ZIP64 file. Adapters `docx`, `xlsx`, `pptx` (policy `lock`) with safe zip reading (entry count, declared and real expanded size, XML depth, no DTD). `diff` reports `touched` when the bytes differ but the adapter sees no change.
- Acceptance: A1 property tests (random bytes, random zips, trailing junk, all four modes) in `butler-chunker`; A3, A5, A6, A7 in `butler-adapters/src/ooxml_tests.rs`; A4 at adapter level (`docx_resave_has_no_changes`) and through the CLI (`crates/butler-cli/tests/m4.rs`); restore is byte-identical (same test).
- A2 dedup benchmark (10 saves, deflated XML plus 750 KB of incompressible media, one word edit per save; `cargo test -p butler-core --test dedup_bench -- --nocapture`): whole-file 5,069,272 B; default CDC 1,387,376 B (3.65x less); zip-aware 797,344 B (6.36x less). The xlsx series is within 0.01% of these numbers. These are synthetic files, not real Word or Excel saves.
- Known limits: A4 uses a generated re-save, not a real Word fixture; `status` does not show `touched` yet (only `diff` does); A7 uses a 64 MiB zero entry against small limits (default limits are checked the same way, by declared size, so the bomb is refused before any data is read); ZIP64 packages use the default chunker; run formatting (bold, italic) and the docx tracked-change text are not shown, only a yes/no flag; XML namespaces are matched by local name; `diff` loads the whole package into memory (up to 2 GiB input limit).
- A8 (manual) done 2026-12-21 on three real files of the owner (kept out of the repository): an M.Tech thesis docx (139 KB), a research workbook xlsx (12 KB) and two successive versions of a project review deck pptx (0.6 MB and 5.5 MB). Findings: a one-word paragraph edit in the thesis shows as one `paragraph` change (block 15); a one-cell edit in the workbook shows as one `cell_value` change with sheet and cell; deck review 1 to review 2 shows slide moves (`slide=2->8`), added and removed slides, title changes and shape text. Limit seen: when a deck is re-authored (Google Slides shapes replaced by layout placeholders) the same text shows as one shape removed and one added, not as unchanged. Commit of the three files after edits took 0.64 s (debug build); the store is 6.9 MB for both versions.

## M5: PDF, image, DICOM, external adapters, HTML diff
- Done: adapters `pdf` (external `pdftotext -layout`, page-level line diff, timeout enforced; config key `adapters.pdftotext`), `image` (size, colour type, 64-bit difference hash, decoded-pixel hash; `pixels_similar` at distance 10 or less of 64, else `pixels_changed`), `dicom` (own small reader: explicit and implicit VR little endian, encapsulated pixel data, tag-level diff, pixel hash). External adapter protocol 1: manifests in `.butler/adapters/<id>/` and the user config folder, one process per request, hard timeout, response checked against the changeset schema, `butler adapters trust <id>` binds approval to the manifest hash in the user config (repository adapters never run before approval; a changed manifest needs approval again). Reference IFC adapter in `adapters-external/ifc/` (Python, IfcOpenShell). `diff --format html` writes one self-contained page (inline CSS, before and after side by side, word-level marks, pictures as data URIs). `diff --show-recalc` and config `diff.show_recalc`; recalculated spreadsheet values use kind `value_recalc`.
- Acceptance: A1 PDF page 4 (`butler-adapters` pdf test; prints SKIPPED when `pdftotext` is missing); A2 image (re-encoded JPEG is `pixels_similar`, crop gives a dimension change, lossless re-encode gives no change); A3 DICOM PatientName `(0010,0010)` on a synthetic file; A4 Python adapter, trust, untrusted not run, malformed reply falls back to binary (`crates/butler-cli/tests/m5.rs`, skipped without Python); A5 IFC wall add (runs when IfcOpenShell is installed, else prints SKIPPED); A6 HTML page tested with a text change and an image pair.
- Known limits: PDF has no pure-Rust fallback, so without poppler the file is shown as binary; EXIF is not read; DICOM big-endian and deflated files and nested sequence items are not listed; the external adapter id is leaked once per adapter (trait wants `&'static str`); the changeset check is structural (serde, schema id), not a full JSON Schema run; HTML has no pptx thumbnails (needs LibreOffice) and the xlsx, docx and pptx views use the same change table as text, not a page-image view; `adapters trust` shows no manifest content, it only prints the path first (the warning lists it); `value_recalc` not asserted through the CLI.

## M6: branches, merge, milestones, tags

Done: `branch [list|create|delete|rename]`, `switch [-c] [--carry]`, `merge <branch>` (fast-forward, three-way, `--abort`), `resolve <path>`, `milestone`, `tag`, `log --graph [--all]`, ref decorations in `log`.

- Merge base: latest common ancestor (note printed when history is criss-cross).
- Text, json (structural, falls back to line merge), ipynb (cell level by nbformat 4.5 ids; falls back to lines without ids) and csv (line merge) implement `FormatAdapter::merge`.
- Lock/store policy and unmergeable files: ours stays, `<name>.theirs.<ext>` and `<name>.base.<ext>` are written, `MERGE_STATE.json` lists the conflict. Exit code 2.
- `commit` refuses while conflicts remain; the merge commit has two parents and `kind = Merge`.
- `merge --abort` puts every touched file back to the pre-merge version.
- Tests: `crates/butler-cli/tests/m6.rs` (A1-A5), property tests in `merge3.rs`.

Known limits:
- `status` shows conflicts (`U`) but not locked or touched states.
- csv merge is line based, not keyed by row.
- Docx/xlsx/pptx content merge is not attempted: policy `lock` gives helper files.
- `switch --carry` refuses any clash; it does not merge local edits into the target.
- A file over 256 MiB is never content-merged.
- The clinical rule against moving branches backwards waits for M10.
- Branch names containing `/` are allowed; a name that is also a revision prefix resolves to the branch first.

## M7: locks, folder remote, push/pull/clone, packs, gc

Done: `remote add|list|remove`, `push`, `pull`, `clone`, `lock`, `unlock [--force]`, `locks`, `whoami`, `gc [--dry-run]`.

- Packs (`objects/packs/pack-<id>.pack/.idx`, SPEC §6.5): the store reads loose objects first, then packs. `fsck` checks pack indexes; `fsck --full` re-hashes each pack against its index checksum.
- Push sends only objects the remote's pack indexes lack, as one new immutable pack, then writes this device's refs under `refs/<device>/`. Tags and milestones go with it.
- Pull copies new packs, records other devices' refs as `refs/remotes/<remote>/<device>/<ref>`, and brings each new tip of the current branch in through `merge` (fast-forward or merge commit). Refs that are not valid names (cloud conflict copies such as `main (1)`) are ignored with a warning.
- Locks: `.butler/locks.json` plus, with a remote, an exclusive-create file in `locks/`. After the 5 s confirmation wait (`locks.confirm_wait_secs`) the owner is re-read. Forced unlocks go to `logs/refs.log` and `locks-history/`.
- Files with policy `lock` are read-only after restore, switch, merge, pull and unlock, and writable after `lock`. `commit` warns, or refuses with `commit.enforce_locks = true` (exit 4).
- Tests: `crates/butler-cli/tests/m7.rs` (A1-A6), remote unit test in `butler-remote`.

Known limits:
- `gc` writes one new pack per run and never merges or prunes packs, and it does not remove unreachable objects that sit inside a pack.
- `gc` has no clinical-profile guard yet (M10).
- Pack reads open the pack file for each object; no memory map.
- `pull` needs a clean working tree and stops at the first conflicting tip; run it again after `resolve` and `commit`.
- `push` sends one branch (default current) plus all tags and milestones.
- The cloud-folder warning appears on `init` only, not once a day on `status` and `commit`.
- `butler unlock-repo --force` (named in the lock error text) is not built.
- Lock files are advisory on cloud folders; a lock force-released by someone else stays in the old holder's `locks.json` until they unlock.

## M8: provenance and research exports

Done: `run [--input p]... [--output p]... [-m] [--shell] -- cmd...`, `rerun [rev]`, `export prov [rev] [--format jsonld|ttl]`, `export rocrate [rev] --to <dir>`.

- `run` hashes the working tree before and after, records changed files as outputs (plus declared `--output` paths), runs the command with no shell unless `--shell`, and commits everything with a `ProvRecord` (`prov` object, `meta.kind = "run"`). Env is allow-listed (`CONDA_DEFAULT_ENV`, `VIRTUAL_ENV`, `PYTHONHASHSEED`); tool versions come from `<tool> --version` for python, node, rustc, cargo, julia, Rscript, ruby, perl and java.
- A failed command is still recorded; `run` then exits 1.
- `rerun` runs the record again in the recorded folder and compares output content hashes. It does not commit, and it exits 1 when any output differs or is missing.
- `ProvRecord` paths carry content hashes (BLAKE3 of the bytes), not manifest ids, so the record can be written before the commit that holds it.
- `export prov` covers every run record in the history up to the version. Entities are `urn:butler:file/<path>@<hash>`, so an output of one run that is the input of the next links up.
- `export rocrate` restores the files of the version and writes `ro-crate-metadata.json` (RO-Crate 1.1 descriptor, root `Dataset`, a `File` per file, a `CreateAction` per run).
- `butler-prov` holds capture and export code and depends only on `butler-types`; core uses it. SPEC §5 draws the arrow the other way; this keeps `run` in core without a cycle.
- Tests: `crates/butler-cli/tests/m8.rs` (skipped when no Python is found), unit tests in `butler-prov`.

Known limits:
- Inputs are only the declared ones; reads are not traced.
- `run` commits all working-tree changes, not only the outputs.
- With `--json`, the command's own stdout comes before the JSON document.
- RO-Crate license is a placeholder entity until a license setting exists; no `ro-crate-preview.html`.
- Provenance of a `squash`/rewrite is not handled (no rewrite commands yet).

## M9: watch, autosave, export proxies

Done: `watch [--interval s]`, `squash-autosave [--to name] [-m]`, proxy checks at `commit` (`--allow-stale-proxy`, `commit.require_proxies`).

- Autosave commits (`kind = Autosave`) go to `refs/autosave/<branch>` and never move the branch. Each one is a full-tree commit whose parent is the previous autosave, or the branch tip for the first.
- `watch` polls file size and mtime twice a second, and saves after `--interval` seconds (default 60) without edits. While any `~$*` file exists anywhere in the folder it waits. A busy repository or a failed save is logged and retried after another quiet period.
- A normal commit removes the branch's autosave ref (the autosaves are superseded). `squash-autosave` refuses when the autosaves are older than the branch tip.
- `squash-autosave` makes one normal commit with the last autosave's tree on the branch tip, deletes the autosave ref and, with `--to`, makes a milestone.
- gc keeps autosave commits alive; push does not send them.
- Proxy rule (§8.7): for each changed source with `proxy=` patterns, `{stem}` is filled in and the glob is matched against the files of the new tree. A pattern is stale when none of its matches changed in this commit, or all changed matches are older (mtime) than the source. Message: `plant.homer changed but exports/plant*.csv was not updated`. With `commit.require_proxies = true` the commit is refused (exit 4) unless `--allow-stale-proxy`.
- Tests: `crates/butler-cli/tests/m9.rs` (A1-A4; the watch test takes about 14 s).

Known limits:
- Done in 1.0.0: `diff` shows proxies' changes "via proxy" (§8.7 item 2) in text, JSON (`via_proxy`) and HTML. Limit: a new, uncommitted source shows as added with no via-proxy section; attributes are read from the working tree, not from each compared commit.
- `watch` polls; it does not use OS file events. A `~$` file anywhere blocks all saves, not only that document.
- `core.autosave` is accepted but not read.
- Autosaves are not pushed or pulled.

## M10: review, signing, clinical profile

Done: `keys generate|show`, `verify [rev]`, `review request|approve|comment|list`, `audit verify`, `profile show`, `commit --reason --deid-override`, clinical checks.

- Keys: ed25519 (`ed25519-compact`). The private seed is a hex file `butler-signing.key` next to the user config (`BUTLER_USER_CONFIG` moves it). On Unix its mode is 0600; on Windows it keeps the permissions of the user config folder. `keys generate` never replaces a key.
- Commits: signed whenever a key exists. The signature covers the id the commit has without its `sig` field (message `butler-sig-v1\0<hex id>`). `verify` rebuilds that id. The clinical profile warns when there is no key.
- Reviews: `Review` objects (verdict Requested, Approved, ChangesRequested or Comment; `Requested` is an addition to SPEC §6.4). Each one is signed and held by `refs/reviews/<id>`. Push, pull and gc carry them. `log` shows approvals next to the commit, and `verify` lists every review with its signature state. A bad signature is exit code 3.
- Clinical profile (`profile.name = "clinical"`): reason for change (10 characters at least, stored in `meta.reason`); de-identification gate on changed DICOM files and CSV files with the `phi` attribute; audit log; refusal of forced branch delete, `gc`, `autosave`, `watch` and `squash-autosave`; a warning on a cloud-folder remote.
- De-identification: the nine DICOM tags of SPEC §12.4 must be empty; a DICOM file that cannot be read is refused. CSV headers are matched after lower-casing and changing spaces and hyphens to `_`; `clinical.deid_columns` (comma list) adds names to the default list and cannot remove any. `--deid-override "<10+ characters>"` lets the commit pass and writes `deid_override` to the audit log.
- Audit log: `logs/audit.log`, one JSON line per event (commit, config, lock, unlock, restore, export, branch create and delete, milestone, tag, review, deid_override), each with `prev_hash` = BLAKE3 of the line before. `logs/audit.head` keeps the newest hash and the count, so a change to the last line or a cut end is found too. `audit verify` exits 3 on any difference.
- Tests: `crates/butler-cli/tests/m10.rs` (A1-A4) and a unit test in `sign.rs`.

Known limits:
- The key file is not password protected, and a public key is not tied to a person: `verify` shows a key fingerprint, there is no trust list yet.
- Anyone who can write the whole `.butler/logs` folder can rewrite both the log and `audit.head`; keep a copy of the head hash elsewhere for strong evidence.
- Refs are logged per command, not per ref write. `push`, `pull` and `merge --abort` are not audit events (a merge commit is).
- The audit log is read whole on each append.
- Other `phi` files than CSV and DICOM are not checked. Merge and run commits need no reason.
- There is no `reset` or amend command, so the "no history rewrite" rule guards `branch delete --force`, `gc` and autosave squash only.
- `unlock-repo --force` and the user-level `clinical` setting are not built.

## M12: Git export

Done: `export git <dest> [--lfs-threshold <bytes>]`.

- It runs `git init` and `git fast-import` (Git must be on PATH). Every commit reachable from a branch, tag or milestone is written in parent-first order with its message, author, time and zone; merge commits keep both parents. Branches become `refs/heads/*`; tags and milestones become `refs/tags/*` (a tag wins over a milestone of the same name). HEAD and the checkout follow the current branch.
- Each commit lists its whole tree (`deleteall` plus one `M` line per file). Files that are not LFS are written byte for byte.
- LFS: a file above the threshold (default 1 MiB; config `export.lfs_threshold`), or with policy `lock` or `store` in `.butlerattributes`, becomes a pointer file. Its bytes go to `.git/lfs/objects/aa/bb/<sha256>`, and `.gitattributes` gets a `filter=lfs` line for it (added to the user's own `.gitattributes` if there is one). With git-lfs installed, `git lfs checkout` brings the real bytes back; without it the working tree shows the pointer.
- The check in `crates/butler-cli/tests/m12.rs` compares `git log` with `butler log`, reads the small blobs with `git cat-file`, and checks the LFS object bytes. It is skipped when Git is missing.

Known limits:
- Policies come from the `.butlerattributes` in the working folder, not from each old commit. Adapter default policies (docx is `lock`) are not applied; only explicit attributes and size.
- A Git working tree may change line ends if `core.autocrlf` is on; the objects are exact.
- Autosave commits, reviews, run records and locks are not exported. There is no import and no incremental export: the target folder must be empty.
- No Git-side signatures: Butler signatures are not carried over.

## M11: desktop GUI

Done: backend `butler-gui` (library), interface texts in English, Hindi and Tamil, static front end, Tauri 2 shell.

- `butler-gui::call(cmd, args)` is the whole backend: one JSON request in, one JSON answer out, using `butler-core` in the same process. Requests: `init open status commit timeline history show diff restore locks lock unlock push pull reviews review i18n languages`. `diff` returns the HTML page of `diff --format html` (so docx paragraphs, xlsx tables, pptx slide lists, images side by side and text all come from the same renderer) and the structured result.
- Restore: "copy" writes the file into a new folder beside the repository (`<name> restored <id>`); "replace" overwrites the working file after a confirm dialog.
- Front end: `crates/butler-gui/ui` (plain HTML, CSS and JS, no build step): open or create a folder, status list with icons by file type, commit dialog (message and optional reason), version timeline with milestones and review marks, per-file history, diff viewer, restore, lock and unlock, push and pull, review panel, language switch. Buttons, a labelled form and a dialog are native elements, so keyboard use and screen readers work; the status line is `role="status"` and errors are `role="alert"`.
- Shell: `crates/butler-gui/src-tauri` (own workspace, so `cargo build --all` and CI do not need web libraries). `cd crates/butler-gui/src-tauri && cargo run`. It builds on Windows with WebView2.
- Tests: `crates/butler-gui/tests/smoke.rs` covers the backend half of A1 (open, status, docx diff in the working folder and between versions, history, restore as a copy and as a replacement, errors); a unit test checks that all three languages have every key.

Measured (A3, release build 1.0.0, Windows 10, idle 8 s after start, no repository): Alfred plus 8 WebView2 processes about 400 MB working set (398 to 402 MB over four runs). Working set counts shared pages once per process, so this overstates the real total. The 150 MB target is not met.

Not done or not checked:
- A1 done 2026-12-21: `crates/butler-gui/tests/window` drives the release window over CDP with Playwright (10 steps: open, create, changes, save, diff, versions, branch create and switch, carry, settings, dark theme), all pass. Run by hand, not in CI.
- A2 (usability test with 5 students, SUS score) needs people.
- The Hindi and Tamil texts were written without a native speaker; have one check them. The diff page itself is English.
- Done in 1.0.0: autosaves collapse into one group in the timeline; native folder picker; branches screen (switch, carry, create, merge); settings and about screens; NSIS and MSI installers (unsigned). The desktop app is named Alfred.

## Butler 1.2.0 and Alfred 1.3.0

Done: search, blame, revert, pick, stash, amend, branch graph, autosaves that stay with a retention time, safe folder changes with `recover`, links, reserved folders of other version control systems, update choices, Windows setup for Butler, install line for PowerShell, new Alfred screens with a tour, versioned guide.

- Replaces from M9: a normal commit no longer removes the autosaves; the retention time does.
- Tests: `cargo test --all`, forced-stop tests (`--features test-hooks`), window tests in `crates/butler-gui/tests/window`, installer tests in CI, and a hand test of the guide on Linux.

Known limits:
- No ready-made programs for Linux yet.
- Not tested: macOS, a real power cut, a screen reader. The installers are not code-signed.
- Tamil and Hindi texts were not checked by a native speaker.

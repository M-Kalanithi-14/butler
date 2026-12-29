# CLAUDE.md

Guidance for Claude Code in this repository. `SPEC.md` is the source of truth; build one milestone at a time (§14).

## Status

M0 done. M1 and M2 done (store, commit, log, show, restore, fsck, status, ignore, config). M3 done (adapters, diff). M4 done (zip-aware chunker, docx/xlsx/pptx; A8 checked on real files). M5 done (pdf, image, dicom, external adapters, html diff). M6 done (branch, switch, merge, resolve, milestone, tag, log --graph). M7 done (packs, gc, folder remote, push/pull/clone, locks). M8 done (run, rerun, PROV-O and RO-Crate export). M9 done (watch, autosave, squash-autosave, export proxies, diff via proxy). M10 done (review, signing, clinical profile). M12 done (Git export). M11 done except A2 (usability test). 1.0.0: MIT OR Apache-2.0, desktop app named Alfred, public repo M-Kalanithi-14/butler. See `CHANGELOG.md` for later releases.

## Commands

- Build: `cargo build --all`
- Test all: `cargo test --all`
- Single test: `cargo test -p butler-cli --test e2e a3_unchanged`
- Kill test (needs hooks): `cargo test -p butler-cli --features test-hooks`
- Lint: `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings`
- Licences: `cargo deny check`
- Desktop app (needs WebView2 or system web libs): `cd crates/butler-gui/src-tauri && cargo run`. It is outside the root workspace on purpose.
- Run: `cargo run -p butler-cli -- --version`; end-to-end tests are in `crates/butler-cli/tests/e2e.rs` (a root `tests/` cannot hold them in a virtual workspace)

## Architecture

Cargo workspace, crates under `crates/` (SPEC §5). Binary is `butler` in `butler-cli`. Other crates are stubs until their milestone.

## Notes

- Git branch is `master`; create `main` from the first commit and use it (SPEC §0.1 rule 3).
- User-level `graphify` rules apply once a `graphify-out/` directory exists: run `graphify query "<question>"` before raw grep, and `graphify update .` after code changes.

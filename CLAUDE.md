# CLAUDE.md

Guidance for Claude Code in this repository. `SPEC.md` is the source of truth; build one milestone at a time (§14).

## Status

M0 done. M1 and M2 done (store, commit, log, show, restore, fsck, status, ignore, config). M3 done (adapters, diff). M4 done (zip-aware chunker, docx/xlsx/pptx; A8 checked on real files). M5 done (pdf, image, dicom, external adapters, html diff). M6 done (branch, switch, merge, resolve, milestone, tag, log --graph). M7 done (packs, gc, folder remote, push/pull/clone, locks). M8 done (run, rerun, PROV-O and RO-Crate export). M9 done (watch, autosave, squash-autosave, export proxies, diff via proxy). M10 done (review, signing, clinical profile). M12 done (Git export). M11 done except A2 (usability test). 1.0.0: MIT OR Apache-2.0, desktop app named Alfred, public repo M-Kalanithi-14/butler (SPEC-001 in docs/specs/). See docs/STATUS.md.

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

## Workflow: spec first, then delegate

The main session runs on Opus. It is the architect and orchestrator and does not write production code. Subagents write, review and test it. `/feature <request>` starts the cycle.

1. **Spec (main session).** Look in `docs/specs/` for a spec of the same feature and edit it; else copy `docs/specs/_TEMPLATE.md` to `docs/specs/<feature-slug>.md`. Ask if a requirement is not clear. Raise the spec version and add one change-log line per edit. Show a short summary and wait for approval.
2. **Implement (`implementer`, Sonnet).** One task (spec section 6) per call; give only the spec path and task ID. Do not pass `model`. Tasks that edit the same files run in sequence.
3. **Review (`reviewer`, Sonnet).** After each task, send the changed files and spec path. Return a BLOCKER to `implementer`, at most 2 times. If the review still fails, start a new `implementer` with `effort: high`, giving it the open findings and what was tried. If that also fails, stop and report.
4. **Test (`test-runner`, Haiku).** Send the spec path. Send failures to `implementer`, then review and test again.
5. **Close (main session).** Update each acceptance criterion's status. If the code differs from the spec for a valid reason, change the spec. Report done, open items, deviations.

Rules: `SPEC.md` stays the source of truth for the product; a feature spec in `docs/specs/` is the contract for one change and must not contradict it. Subagents do not edit `SPEC.md` or `docs/specs/`. Keep subagent reports short.

# Spec: Open-source licence, Alfred desktop app, open items, release 1.0.0

- Spec ID: SPEC-001
- Version: 0.5
- Status: Done
- Owner: Opus (main session)

## 1. Aim

Make Butler open source under MIT OR Apache-2.0, ship the desktop app under the name Alfred with new screens and a better look, close the open milestone items that need no outside people, and publish release v1.0.0 with the CLI and an Alfred installer.

## 2. Scope

- In scope:
  - Licence change for every crate, the desktop shell and the docs.
  - Rename of the desktop app (window, installer, product name, interface title) to Alfred. The CLI, the crates and the `.butler` repository format keep the name Butler.
  - Alfred: branding, visual redesign, new screens (welcome, branches, settings, about), folder picker, autosave grouping, Windows installer.
  - Open items: M9 "diff via proxy" (SPEC §8.7 item 2), M11 A1 (driven window test), M11 A3 (memory of a release build), M4 A8 (manual check on three real files).
  - README, CONTRIBUTING, CHANGELOG, GitHub Pages site.
  - Release v1.0.0 on GitHub.
- Out of scope:
  - Making the existing private repository public: it stays private. Production lives in a new public repository `M-Kalanithi-14/butler` (FR-18).
  - M11 A2 (usability test with 5 students) and the native-speaker check of the Hindi and Tamil texts: both need people. They stay listed as open in docs/STATUS.md and the release notes.
  - Code signing of the installer (no certificate).
  - macOS and Linux installers (no build machine; CI builds the CLI only).

## 3. Functional requirements

| ID | Requirement | Priority |
|----|-------------|----------|
| FR-1 | `LICENSE` is replaced by `LICENSE-MIT` and `LICENSE-APACHE`. Every crate and `src-tauri` declare `license = "MIT OR Apache-2.0"` (workspace crates through `license.workspace = true`). | Must |
| FR-2 | `cargo deny check` still passes; no crate has a proprietary licence string. | Must |
| FR-3 | `butler diff <source>` for a file with `proxy=` patterns shows the binary view, then the ChangeSets of the matching proxy files under the heading "via proxy", in text, JSON and HTML output. JSON adds a `via_proxy` array; the schema in `docs/schemas/` is updated. | Must |
| FR-4 | Desktop app: `productName` "Alfred", window title "Alfred", identifier `org.butler.alfred`, interface title "Alfred" in all three languages, new icon set (`.ico`, `.png` sizes) from one SVG source in `crates/butler-gui/src-tauri/icons/alfred.svg`. | Must |
| FR-5 | Welcome screen when no repository is open: open folder (native folder picker), create repository, list of up to 8 recent folders (kept in local storage), short explanation of what Alfred does. | Must |
| FR-6 | Branches screen: list branches with the current one marked, switch, create from the current version, merge into the current branch; conflicts are shown with the existing `resolve` flow or a clear message. | Must |
| FR-7 | Settings screen: language, theme (system, light, dark), author name and e-mail (user config through `butler-core` config). | Must |
| FR-8 | About screen: Alfred and Butler version, licence (MIT OR Apache-2.0), link to the project page. | Must |
| FR-9 | Timeline collapses consecutive autosave commits into one expandable group. | Should |
| FR-10 | Visual redesign: sidebar navigation between Changes, Versions, Branches, Settings, About; design tokens in CSS custom properties; light and dark themes; empty states for every list; focus styles visible; no layout shift on load. | Must |
| FR-11 | All new interface texts exist in English, Hindi and Tamil (the existing key test passes). | Must |
| FR-12 | New backend requests in `butler-gui::call`: `branches`, `branch_create`, `switch`, `merge`, `config_get`, `config_set`, `version`. Each has a smoke test. | Must |
| FR-13 | `tauri.conf.json` has `bundle.active = true` with NSIS and MSI targets; `cargo tauri build` produces an installer on Windows. | Must |
| FR-14 | Version 1.0.0 in the workspace, `src-tauri/Cargo.toml` and `tauri.conf.json`. `butler --version` prints 1.0.0. | Must |
| FR-15 | README: what Butler and Alfred are, feature list, file-type table, install (CLI and Alfred), quick start, Alfred screenshots, architecture outline, docs links, contributing, licence section. Add `CONTRIBUTING.md` and `CHANGELOG.md`. | Must |
| FR-16 | Pages site (`site/`): Alfred section with screenshots, download section pointing to the v1.0.0 release, licence in the footer. `python site/build.py` still builds. | Must |
| FR-18 | New public repository `M-Kalanithi-14/butler` holds production: one fresh commit of the sanitised tree (no history from the private repo), author e-mail the GitHub noreply address, no test samples or personal data of others and no private e-mails or personal paths in any file; the owner may be named (copyright "MK", GitHub account); `main` protected (no force push, no deletion, pull request with passing CI required); project links in README, site, UI and Cargo point to it; Pages served from it. The private repo stays as the working copy. | Must |
| FR-17 | GitHub release `v1.0.0` with `butler-1.0.0-windows-x64.exe`, the Alfred NSIS installer, the MSI, and `SHA256SUMS.txt`; notes from CHANGELOG with known gaps. | Must |

## 4. Non-functional requirements

| ID | Requirement | Measurable limit |
|----|-------------|------------------|
| NFR-1 | Accessibility | All controls reachable by keyboard; visible focus; text contrast at least 4.5:1 in both themes; landmarks and `aria-current` on the active nav item. |
| NFR-2 | Memory (M11 A3) | Release build, idle 8 s after start, no repository: app plus WebView2 processes measured and recorded in STATUS.md (target 150 MB; record the number whether or not it is met). |
| NFR-3 | No front-end build step | Plain HTML, CSS and JS stay; no npm in the app build. |
| NFR-4 | Dependencies | Only `tauri-plugin-dialog` may be added (folder picker). Its licence passes the `cargo deny` rules. |
| NFR-5 | CI | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all` pass. |

## 5. Design

- Files to change:
  - Licence: `LICENSE` (delete), `LICENSE-MIT`, `LICENSE-APACHE` (new), `Cargo.toml` (`[workspace.package] license`, `version`), `crates/*/Cargo.toml`, `crates/butler-gui/src-tauri/Cargo.toml`.
  - Proxy diff: `crates/butler-core` diff path, CLI rendering in `crates/butler-cli`, HTML renderer, the diff schema in `docs/schemas/`; test beside the existing M9 tests.
  - Alfred: `crates/butler-gui/src/lib.rs` (new requests), `src/i18n.rs` (keys), `ui/index.html`, `ui/style.css`, `ui/app.js`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `src-tauri/src/main.rs` (dialog plugin), `src-tauri/capabilities/` if the plugin needs a permission, `src-tauri/icons/`.
  - Window test: `crates/butler-gui/tests/window/` (Node + Playwright, connects to the WebView2 window over CDP with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222`). Not part of `cargo test`; run by hand and documented in STATUS.md. It also captures the screenshots for the README and site into `docs/img/`.
  - Docs: `README.md`, `CONTRIBUTING.md`, `CHANGELOG.md`, `site/index.html`, `site/style.css`, `docs/STATUS.md`.
- Interfaces: new `call` requests take and return JSON in the style of the existing ones, e.g. `branches` returns `{"current":"main","branches":[{"name":..,"head":..}]}`.
- Constraints and assumptions:
  - The repository format and the CLI binary name do not change.
  - The release is built on this Windows machine. The Alfred installer is unsigned; the release notes say so.
  - GitHub Pages on a private repository needs a paid GitHub plan. If Pages is not available, the site is still built and committed, and the release notes do not link to it.
  - M4 A8 needs three real files (docx, xlsx, pptx) from the owner.

## 6. Tasks (for the implementer)

| Task ID | Description | Files | Depends on |
|---------|-------------|-------|------------|
| T-1 | Licence change (FR-1, FR-2) and version 1.0.0 (FR-14). | Cargo.toml files, LICENSE-* | - |
| T-2 | Diff via proxy (FR-3) with tests. | butler-core, butler-cli, schemas | T-1 |
| T-3 | Backend requests (FR-12) with smoke tests; dialog plugin wiring. `config_get`/`config_set` work without `repo` through new free functions in `butler-core/src/config.rs` for the user config (no audit entry). | butler-gui/src, src-tauri, butler-core/src/config.rs | T-1 |
| T-4 | Alfred front end: branding, sidebar, new screens, autosave grouping, redesign, i18n (FR-4 to FR-11). | butler-gui/ui, i18n.rs, icons | T-3 |
| T-5 | Installer config (FR-13); build the installer once to prove it. | tauri.conf.json | T-4 |
| T-6 | Driven window test and screenshots (M11 A1), memory reading of the release build (NFR-2). | butler-gui/tests/window, docs/img | T-5 |
| T-7 | README, CONTRIBUTING, CHANGELOG, site (FR-15, FR-16). | docs, site | T-6 |
| T-8a | Sanitise scan of the tree (opensource-sanitizer); fix findings. | all | T-7 |
| T-8 | Main session: STATUS.md, CLAUDE.md status, M4 A8 with the owner's files, commit, tag, build, release (FR-17). | - | T-7 |

## 7. Acceptance criteria (for the test-runner)

| AC ID | Criterion (Given / When / Then) | Test file | Status |
|-------|--------------------------------|-----------|--------|
| AC-1 | Given the workspace, when `cargo metadata` is read, then every package licence is `MIT OR Apache-2.0`, and `cargo deny check licenses` passes. | manual command | Pass |
| AC-2 | Given `*.homer proxy=exports/{stem}*.csv` and a commit that changes both, when `butler diff plant.homer` runs, then the output has the binary line and a "via proxy" section with the CSV cell change; JSON has `via_proxy` and validates against the schema. | butler-cli tests | Pass |
| AC-3 | Given a repository with two branches, when the `branches`, `switch`, `branch_create`, `merge` requests run, then the results match the CLI. | butler-gui/tests/smoke.rs | Pass |
| AC-4 | Given `config_set` of the author name, when `config_get` runs, then it returns the name; `version` returns 1.0.0. | butler-gui/tests/smoke.rs | Pass |
| AC-5 | All languages have every key. | butler-gui i18n unit test | Pass |
| AC-6 | Given the running Alfred window, when the window test opens a test repository, saves a version, views a diff, switches branch and changes theme, then each step shows the expected element. | butler-gui/tests/window | Pass |
| AC-7 | `cargo tauri build` writes an NSIS and an MSI installer named Alfred 1.0.0. | manual command | Pass |
| AC-8 | `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --all` pass. | all | Pass |
| AC-9 | `python site/build.py` builds without errors and `site/dist/index.html` contains the Alfred section. | manual command | Pass |
| AC-10 | Release `v1.0.0` exists with four assets and the checksums match. | `gh release view` | Pass |

## 8. Change log

| Version | Date | Change |
|---------|------|--------|
| 0.1 | 2026-12-21 | First draft. |
| 0.2 | 2026-12-21 | T-3 may add user-config free functions in butler-core so settings work with no repository open (FR-7). |
| 0.3 | 2026-12-21 | Owner asked for a new public repo `butler` as production, no personal data or samples committed, protected `main` (FR-18, T-8a). Release goes to the new repo. |
| 0.4 | 2026-12-21 | Owner allows being named in the public repo; licence stays MIT OR Apache-2.0, copyright "MK". |
| 0.5 | 2026-12-21 | Close: AC-1 to AC-9 pass (102 tests; window test 10 steps). Deviations: NFR-2 memory about 400 MB, target 150 MB not met; FR-6 merge conflicts show a message (no resolve request in the GUI backend); FR-3 new uncommitted source shows no via-proxy; icons drawn with Pillow, not `cargo tauri icon`. |
| 0.6 | 2026-12-21 | Released v1.0.0 on public M-Kalanithi-14/butler (one fresh commit, noreply author, main protected); checksums verified after download. Binaries built with --remap-path-prefix so no local paths are embedded. |

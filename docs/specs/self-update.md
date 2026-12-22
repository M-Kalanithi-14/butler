# Spec: Check for updates and update in place (Butler CLI and Alfred)

- Spec ID: SPEC-003
- Version: 0.3
- Status: Approved
- Owner: Opus (main session)

## 1. Aim

Let Butler and Alfred check for a newer release, automatically or on request, and replace themselves with it after the user agrees, accepting only files signed by the project's update key.

## 2. Scope

- In scope: an update manifest per product on the public site, signing of release files, `butler update` in the CLI, an Updates section in Alfred, the release steps that produce signed files and manifests.
- Out of scope: Windows code signing (Authenticode), macOS and Linux binaries, delta updates, downgrades, a server of our own.

## 3. Functional requirements

| ID | Requirement | Priority |
|----|-------------|----------|
| FR-1 | Two manifests on GitHub Pages: `https://m-kalanithi-14.github.io/butler/updates/butler.json` and `.../updates/alfred.json`. Fixed URLs, so the CLI and Alfred releases (tags `vX.Y.Z` and `alfred-vX.Y.Z`) never mix. | Must |
| FR-2 | Alfred uses the Tauri updater plugin: `createUpdaterArtifacts`, the project public key in `plugins.updater.pubkey`, endpoint = the Alfred manifest (Tauri static JSON format), `installMode` passive. | Must |
| FR-3 | Alfred Settings, section Updates: "Check for updates automatically" switch; "Check now" button; when an update is found, show version and notes, then "Download and install" (progress, then restart). Nothing is downloaded or installed without that click. | Must |
| FR-4 | `butler update` checks and, if newer, asks "Install Butler X.Y.Z? [y/N]", downloads, verifies the signature and the SHA-256, replaces the running exe (rename-and-replace on Windows) and prints the new version. `butler update --check` only reports. `--yes` skips the question for scripts. | Must |
| FR-5 | Automatic check on start (owner's choice: no daily timer). CLI: each time `butler` starts a command, a check runs in a background thread; when the command ends, if a newer version was found, one line on stderr ("Butler 1.2.0 is available. Run `butler update`."). It waits at most 3 s past the command's end, never prints with `--json`, never runs when `CI` is set or for `butler update` itself, and never fails the command. Alfred: one check each time the app opens; a quiet banner offers the update. | Must |
| FR-6 | Setting `update.auto_check` (bool, default true) in the user config, shared by both apps; `butler config set update.auto_check false` or the Alfred switch turns it off. | Must |
| FR-7 | Verification: the CLI verifies a minisign signature of the downloaded file with the same public key as Alfred, embedded at build time, and the SHA-256 in the manifest. Any mismatch aborts and leaves the installed version untouched. | Must |
| FR-8 | Privacy: a check sends only an HTTPS GET for the manifest (plus the file download when the user agrees). No identifiers, no telemetry. Stated in the guide. | Must |
| FR-9 | Release procedure documented in `docs/RELEASING.md` (private) and automated by a script: build with path remapping, sign with the update key, compute SHA-256, write both manifests, update the site's SHA-256 boxes, private repo first, then replicate. | Must |
| FR-10 | Versions: this ships as Butler 1.1.0 (CLI) and Alfred 1.2.0. | Must |
| FR-11 | Package managers (owner's request): winget manifests for `MK.Butler` (portable exe) and `MK.Alfred` (NSIS installer) submitted as a pull request to `microsoft/winget-pkgs`; a Scoop bucket repo `M-Kalanithi-14/scoop-butler` with `butler.json` and `alfred.json` (with `checkver`/`autoupdate` from GitHub releases). Both use the released URLs and SHA-256 sums; the guide's install page lists `winget install` and `scoop install`. | Must |

## 4. Non-functional requirements

| ID | Requirement | Measurable limit |
|----|-------------|------------------|
| NFR-1 | Security | Unsigned or wrongly signed files are refused (tested). Private key never in either repo. |
| NFR-2 | Availability | A failed or slow check never breaks a command; timeout 3 s for the automatic check. |
| NFR-3 | Dependencies | New crates only for HTTP (TLS), minisign verification and self-replace; licences pass `cargo deny`. |

## 5. Design

- Key: one minisign key pair made with `cargo tauri signer generate`, with a random password. Private key and password kept in `%USERPROFILE%\\.butler-release\\` (outside both repos) and as GitHub Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` in the public repo (owner's choice). Public key in `tauri.conf.json` and in `butler-cli` source.
- CLI manifest (own small JSON): `{"version","notes","pub_date","url","sha256","signature"}`.
- Files: `crates/butler-cli` (new `update` command and auto-check hook), `crates/butler-core/src/config.rs` (known keys), `crates/butler-gui` (Settings section, i18n), `src-tauri` (plugin, capabilities), `site/updates/*.json`, `scripts/release.ps1` (private), `docs/guide/commands.md`, `docs/guide/alfred.md`.

## 6. Tasks

| Task ID | Description | Depends on |
|---------|-------------|------------|
| T-1 | CLI: `butler update`, `--check`, `--yes`, auto-check, verification, tests with a local test key and a local HTTP server | key |
| T-2 | Alfred: updater plugin, Settings section, i18n, window test with a local manifest | key |
| T-3 | Release script and manifests; docs | T-1, T-2 |
| T-4 | Main session: release Butler 1.1.0 and Alfred 1.2.0, replicate, verify an update from 1.1.0 to a test 1.1.1 build locally | T-3 |

## 7. Acceptance criteria

| AC ID | Criterion | Status |
|-------|-----------|--------|
| AC-1 | `butler update --check` against a local manifest reports the newer version; `butler update --yes` replaces the exe and `butler --version` shows the new one | Not run |
| AC-2 | A file with a bad signature or SHA-256 is refused and the old exe still runs | Not run |
| AC-3 | Auto-check prints the notice when a newer version exists, never with `--json` or `CI=1` or when `update.auto_check` is false, and a 10 s server delay does not delay the command by more than 3 s | Not run |
| AC-4 | Alfred "Check now" finds an update from a local manifest and installs it after the click | Not run |
| AC-5 | fmt, clippy, `cargo test --all`, `cargo deny check` pass | Not run |

## 8. Change log

| Version | Date | Change |
|---------|------|--------|
| 0.1 | 2026-12-22 | First draft. |
| 0.2 | 2026-12-22 | Owner: check on every start instead of once a day; on by default; key kept locally and as GitHub secrets. Approved. |
| 0.3 | 2026-12-22 | Added FR-11: winget and Scoop, done at release time. |

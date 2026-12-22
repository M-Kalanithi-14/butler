# Spec: Alfred 1.1.0 (remote buttons, OLED theme, contrast, polish) and feedback form

- Spec ID: SPEC-002
- Version: 0.1
- Status: Draft
- Owner: Opus (main session)

## 1. Aim

Release Alfred 1.1.0 alone, with push and pull shown as coming soon, an OLED black theme, readable language controls in every theme and a richer interface, and give users a feedback form whose answers land in the owner's Google Drive.

## 2. Scope

- In scope: `crates/butler-gui` (ui, i18n, tauri.conf), Alfred installers, site download section and checksums, a Google Form for feedback, links to it from Alfred and the site.
- Out of scope: the Butler CLI (stays 1.0.0), the remote feature itself, code signing.

## 3. Functional requirements

| ID | Requirement | Priority |
|----|-------------|----------|
| FR-1 | Push and pull buttons are disabled (`disabled`, `aria-disabled`), greyed, and each has a small "?" control. Hover, focus or click shows a tooltip: remote sync is coming in a later version. Works by keyboard and screen reader (`aria-describedby`). | Must |
| FR-2 | Theme setting gains "Black (OLED)": pure `#000` background, near-black raised surfaces, no large grey fills, text and accent at 4.5:1 or more. Stored like the other themes. | Must |
| FR-3 | The language bar (label and select in the sidebar) meets 4.5:1 contrast for text and 3:1 for the control border in light, dark and OLED themes; the open dropdown list is readable in each. | Must |
| FR-4 | UI enrichment within the existing structure: line icons from one set instead of emoji file icons, consistent spacing on a 4 px grid, empty states, hover and focus states, a status bar showing branch and repository, and the butler icon in the About screen. No new features beyond those listed. | Must |
| FR-5 | All new text in English, Hindi and Tamil. | Must |
| FR-6 | Alfred version 1.1.0 in `tauri.conf.json` and `src-tauri/Cargo.toml`; the workspace and CLI stay 1.0.0. | Must |
| FR-7 | A "Send feedback" link in Alfred (About and Settings) and on the site opens the Google Form. | Must |
| FR-8 | Google Form in the owner's Drive: choice of anonymous or with contact; contact fields (name, e-mail) shown only for "with contact"; what was used, what worked, what did not, rating 1 to 5, permission to quote. E-mail collection off, so anonymous answers carry no account data. Responses stored in a linked Google Sheet in Drive. | Must |
| FR-9 | Public release `alfred-v1.1.0` with the NSIS and MSI installers and `SHA256SUMS.txt`; v1.0.0 stays. The site's download section and its SHA-256 boxes are updated in the private repo first, then replicated. | Must |

## 4. Non-functional requirements

| ID | Requirement | Measurable limit |
|----|-------------|------------------|
| NFR-1 | Contrast | Measured pairs recorded in the review, all at or above WCAG AA. |
| NFR-2 | No new build step or npm in the app | Plain HTML, CSS and JS. |
| NFR-3 | Privacy | Binaries built with `--remap-path-prefix`; no personal data in the public repo. |

## 5. Design

- Files: `crates/butler-gui/ui/{index.html,style.css,app.js}`, `crates/butler-gui/src/i18n.rs`, `crates/butler-gui/src-tauri/{tauri.conf.json,Cargo.toml}`, `crates/butler-gui/tests/window/window.mjs` (new steps), `site/index.html`, `docs/guide/alfred.md`.
- Icons: inline SVG line icons (Lucide shapes, ISC licence) in the HTML, no package.
- Form: created through the Google Forms API with the owner's account.

## 6. Tasks

| Task ID | Description | Files | Depends on |
|---------|-------------|-------|------------|
| T-1 | FR-1, FR-2, FR-3, FR-4, FR-5, FR-6 | butler-gui | - |
| T-2 | Window test steps for disabled sync, OLED theme, language bar; retake screenshots | tests/window, docs/img | T-1 |
| T-3 | Main session: Google Form and Sheet (FR-8), link it (FR-7) | ui, site | owner sets up access |
| T-4 | Main session: build, release, checksums private first, replicate (FR-9) | - | T-2, T-3 |

## 7. Acceptance criteria

| AC ID | Criterion | Test | Status |
|-------|-----------|------|--------|
| AC-1 | Push and pull are disabled and the "?" tooltip shows on focus | window test | Not run |
| AC-2 | OLED theme sets a `#000` background and persists after restart | window test | Not run |
| AC-3 | Language bar contrast at or above 4.5:1 in all three themes | reviewer measurement | Not run |
| AC-4 | All languages have every key | i18n unit test | Not run |
| AC-5 | fmt, clippy, `cargo test --all` pass | all | Not run |
| AC-6 | A test submission of each kind (anonymous, with contact) appears in the Sheet | manual | Not run |
| AC-7 | Release `alfred-v1.1.0` exists, checksums match, site shows the same hashes | `gh release view`, download | Not run |

## 8. Change log

| Version | Date | Change |
|---------|------|--------|
| 0.1 | 2026-12-22 | First draft. |

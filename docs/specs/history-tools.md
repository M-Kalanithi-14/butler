# Spec: History search and blame, undo commands, merge screen, Explorer menu, retention

- Spec ID: SPEC-004
- Version: 0.2
- Status: Approved
- Owner: Opus (main session)

## 1. Aim

Give Butler and Alfred five features that comparable tools have: find text across history and see who changed each part of a file, undo-style commands, a merge and conflict screen in Alfred, "Save a version" from the File Explorer menu, and automatic retention of old autosaves.

## 2. Scope

- In scope: items 3, 4, 5, 6 and 11 of the feature-gap list of 2026-12-22.
- Out of scope: Explorer overlay icons (need a COM shell extension and are limited by Windows to a few slots), the Windows 11 first-level menu (needs a signed MSIX package; see item 13), hosted sync, AI features.

## 3. Functional requirements

| ID | Requirement | Priority |
|----|-------------|----------|
| FR-1 | `butler search <text> [--path <glob>] [--regex] [--all-branches]` lists versions where the text was added or removed, with file and adapter unit (paragraph, row, cell, slide, key), newest first. Uses the adapters, so a Word paragraph or a CSV cell is found, not only plain text. `--json` output with a schema. | Must |
| FR-2 | `butler blame <file> [--rev <rev>]` shows, for each unit of the file (paragraph, row, cell, slide, line), the version, author and date that last changed it. Falls back to whole-file for binary. `--json`. | Must |
| FR-3 | `butler revert <rev> [-- <paths>]` makes a new version that undoes that version's changes; conflicts use the existing resolve flow. | Must |
| FR-4 | `butler stash [push -m <msg>]`, `stash list`, `stash pop [<n>]`, `stash drop [<n>]`: put working changes aside and bring them back. Stashes are local, never pushed. | Must |
| FR-5 | `butler pick <rev> [-- <paths>]`: apply one version's changes from another branch onto the current one, as a new version (cherry-pick). | Must |
| FR-6 | `butler commit --amend [-m <msg>]`: change the message (and optionally the content) of the latest version, refused if that version has been pushed, reviewed or signed. | Must |
| FR-7 | Alfred: search box in Versions (FR-1), "Who changed this" view in file history (FR-2), buttons Revert this version, Stash changes / Restore stashed changes, Copy this change to the current branch (FR-3 to FR-5), Edit last message (FR-6). | Must |
| FR-8 | Alfred merge screen: choose a branch to merge in; preview of what will change; when conflicts arise, a list of conflicting files, side-by-side view per file using the adapter diff, and per file "keep mine", "keep theirs" or "edit and mark resolved", then finish the merge. Uses `merge` and `resolve` in butler-core. | Must |
| FR-9 | Explorer menu (classic menu; on Windows 11 under "Show more options"): on a file in a Butler folder "Save a version", "Show history in Alfred", "Lock"/"Unlock"; on a folder background "Open in Alfred", "Save a version of this folder". Installed per user under `HKCU\Software\Classes` (no admin) by the Alfred installer and by `butler shell install`, removed by the uninstaller and `butler shell uninstall`. Entries call `butler` or Alfred with the path; nothing runs at Explorer start-up. | Must |
| FR-10 | Retention (owner's choice: on by default, 30 days). Settings `retention.enabled` (default true) and `retention.autosave_days` (default 30; whole number 1 to 3650). After each commit and on `butler gc`, autosave versions older than N days that are not tagged, milestoned, reviewed, signed or pushed are squashed away, then unreachable objects are collected. `butler gc --dry-run` lists what would go. Alfred Settings: an on/off switch and a drop-down with 15, 30, 60 and 90 days plus "Custom...", which shows a number field (1 to 3650 days, validated, with a clear error). CLI: `butler config set retention.autosave_days <n>`. Never removes a normal (non-autosave) version. | Must |
| FR-11 | All new interface text in English, Hindi and Tamil; guide pages for every new command and screen. | Must |

## 4. Non-functional requirements

| ID | Requirement | Measurable limit |
|----|-------------|------------------|
| NFR-1 | Search speed | 1,000 versions of a 50-file project searched in under 10 s on the release build (record the figure). |
| NFR-2 | Safety | Every destructive step (amend, stash drop, retention) is refused or dry-run-able as stated; tests prove no tagged, reviewed, signed or pushed version is removed. |
| NFR-3 | No admin rights | Explorer menu works for a per-user install. |

## 5. Design

- butler-core: `search`, `blame` (unit-level, from adapter ChangeSets walked through history), `revert`, `pick` (three-way merge of one change), `stash` (refs under `refs/stash/` in `.butler/`, not pushed), `amend`, retention in `gc`.
- butler-cli: new subcommands, JSON schemas in `docs/schemas/`.
- butler-gui: new `call` requests and screens; Alfred accepts a path argument on start (`alfred.exe --open <folder>` / `--history <file>`) for the Explorer menu.
- Installer: NSIS hooks in `tauri.conf.json` (`bundle.windows.nsis.installerHooks`) write and remove the registry keys; MSI gets the same through WiX fragments.

## 6. Tasks

| Task ID | Description | Depends on |
|---------|-------------|------------|
| T-1 | core + CLI: search, blame (FR-1, FR-2) | - |
| T-2 | core + CLI: revert, pick, stash, amend (FR-3 to FR-6) | - |
| T-3 | core + CLI: retention (FR-10) | T-2 |
| T-4 | CLI `butler shell install/uninstall`, Alfred path arguments, installer hooks (FR-9) | - |
| T-5 | Alfred screens: search, blame, undo buttons, merge screen, retention settings (FR-7, FR-8, FR-10) | T-1, T-2, T-3 |
| T-6 | Guide pages and i18n (FR-11); window test steps | T-5 |
| T-7 | Main session: release Butler 1.2.0 and Alfred 1.3.0 through the signed update channel | T-6, SPEC-003 released |

## 7. Acceptance criteria

| AC ID | Criterion | Status |
|-------|-----------|--------|
| AC-1 | Search finds a sentence added in version 3 of a docx and removed in version 7, reporting both, with paragraph numbers | Not run |
| AC-2 | Blame on a CSV reports the version that last changed each row; on a docx each paragraph | Not run |
| AC-3 | Revert, pick, stash push/pop and amend behave as stated; amend of a pushed or signed version is refused | Not run |
| AC-4 | Alfred merge screen resolves a two-file conflict with one "keep mine" and one "keep theirs" and finishes the merge | Not run |
| AC-5 | After `butler shell install`, the registry keys exist under HKCU and invoke the right command; `uninstall` removes them all | Not run |
| AC-6 | Retention removes only old untagged, unreviewed, unsigned, unpushed autosaves; `--dry-run` lists the same set | Not run |
| AC-7 | fmt, clippy, `cargo test --all`, test-hooks tests, `cargo deny`, window test pass | Not run |

## 8. Change log

| Version | Date | Change |
|---------|------|--------|
| 0.1 | 2026-12-22 | First draft. |
| 0.2 | 2026-12-22 | Approved. Retention on by default at 30 days; Alfred offers 15, 30, 60, 90 days or a custom number (1 to 3650). |

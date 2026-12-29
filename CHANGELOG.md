# Changelog

> [!WARNING]
> **Update Butler 1.0.0 to 1.2.0 and Alfred 1.0.0 to 1.3.0.** Butler 1.2.1 and Alfred 1.3.1 fix two security faults:
>
> - A saved version from a shared folder or a project someone gave you could put files outside your project or inside `.butler`. `butler pull` could also replace existing files.
> - Comparing versions could run a PDF program chosen by the project or an add-on reader whose files changed after you approved it.
>
> **Earlier repairs.** Butler 1.2.0 and Alfred 1.3.0 fixed these faults in older versions: clone and pull could write into hidden folders, the `.git` folder was saved, `butler gc` could delete saved versions, a file could go missing after a branch change, and a lock gave write permission to all users on Linux and macOS.
>
> Update with `butler update`, or in Alfred with Settings > Updates. If Scoop installed them, run `scoop update`, then `scoop update butler alfred`. Details: https://m-kalanithi-14.github.io/butler/docs/releases.html
>
> **Clinical audit gaps repaired in Butler 1.3.0 and Alfred 1.4.0.** Up to Butler 1.2.1 and Alfred 1.3.1, these actions leave no line: delete a tag or milestone, rename or change a branch, a merge that only moves the branch forward, pull, push and stash. The repair covers new actions only. On older versions, keep a separate record. Other projects are not affected.
>
> **Installed with Scoop: do not use the update button of Alfred 1.2.0 to 1.3.1.** It installs a second Alfred, and the copy from Scoop stays old. Use `scoop update alfred`. In Butler 1.1.0, `butler update` replaces the file without telling Scoop or winget; use `scoop update butler`. Butler 1.2.0 repairs this for Butler.

## Butler 1.3.0 and Alfred 1.4.0 (unreleased)

- Linux x86_64: install Butler with `install.sh` and add Alfred with `butler install alfred`. Both programs also have Debian and RPM packages. Alfred is available as an AppImage.
- The clinical audit log now records the actions listed above. Missing entries from earlier versions cannot be reconstructed.

- Butler commands that ask for confirmation now decline without a terminal unless you pass `--yes`. Piping `y` no longer confirms the action.

## Butler 1.2.1 and Alfred 1.3.1 (2026-12-26)

### Security
- **Files outside your project.** A saved version from a shared folder (`butler clone` or `butler pull`) or a project someone gave you could put files outside your project or inside the hidden `.butler` folder. This could happen just by switching branches. `butler pull` could also replace existing files. The programs now refuse the version and name the unsafe path before changing your project files. A refused `butler pull` may leave fetched packs and remote names inside `.butler`.
- **Comparing versions.** A project could choose a program to read PDFs and run it without asking you. An add-on reader could still run after its files changed because your approval covered only its description. Butler and Alfred now ignore the project's PDF program setting and check every file in an approved reader's folder.

### What to do after updating
- If you used a folder you do not trust, check beside and above your project folder for unfamiliar or changed files. Do not open unfamiliar files. Restore changed files from a trusted backup. **If you already compared versions in a project you do not trust, run a virus check now.**
- If you set the PDF program in a project, set it in your own user settings instead: `butler config set --global adapters.pdftotext <path>`. Use the path to a program you trust.
- Old approvals for add-on readers (external adapters) no longer count. Check the reader's files and approve it again only if you trust it: `butler adapters trust <reader>`. Repeat this if a file is added, changed, removed or renamed.

## Butler 1.2.0 and Alfred 1.3.0 (2026-12-24)

### Security
- A harmful remote folder could place files in the hidden `.git` folder of a project through `butler clone` and `butler pull` (Butler 1.0.0 and 1.1.0; in Alfred only Get in 1.0.0). A file placed there, for example a Git hook, can start a foreign program. Butler now leaves such files out. This also covers short names of Windows (`GIT~1`), other spellings and links. Correction of 2026-12-24: this entry said that `.butler` is covered too, and that every path is checked. That was wrong; see the warning above.
- On Linux and macOS, `butler lock` gave write permission to all users of the computer. Now only the owner of the file gets it. This concerned only programs built from the source code.

### Added in both programs
- Search in every version, also inside Word, Excel and PowerPoint files (`butler search`).
- Who changed this: the last version and person for each line, row or paragraph (`butler blame`).
- Undo a version with a new one (`butler revert`), take one version from another branch (`butler pick`), put changes aside (`butler stash`), edit the last message (`butler commit --amend`).
- Branch graph: beside the versions in Alfred, as a PNG file with `butler graph`.
- Autosaves stay after you save a version. They are listed, can be restored, and are removed after 30 days (you can change this or turn it off).
- Update choices: never, tell me, download and tell me, download and install.
- Safe folder changes: a command that changes the folder puts everything back when a step fails. After a power cut, `butler recover` or a banner in Alfred offers the repair.
- Symbolic links are saved and written back as links. On Windows this needs Developer Mode.
- Dates show how long ago they were.
- A new guide for beginners, and one link to ask a question or share feedback.

### Added in Butler 1.2.0
- An installer with a window, for everyone or only for you, that adds Butler to PATH.
- One line in PowerShell installs or updates Butler for you only, without administrator rights; with `-Alfred` also Alfred.
- `butler shell install` adds Butler to the right-click menu of the File Explorer. `butler path` adds it to PATH, removes it and restores an older PATH.
- `butler resolve --keep mine` or `--keep theirs`; `butler config set --global`.

### Added in Alfred 1.3.0
- A guided tour, a merge screen, a clearer look in light, dark and black.
- Warning for unverified languages (Tamil and Hindi).
- Autosave while you work, the list of autosaves, and the settings for old ones.

### Changed
- An empty message is refused. `butler commit --amend` names the changed files that it takes into the version.
- A file name that Windows cannot tell from another one (only the letter case differs) is refused.

### Fixed
- `butler gc` could delete stored versions when the hidden folder `.butler/refs` could not be read at that moment (Butler 1.0.0 and 1.1.0). Now it stops and deletes nothing.
- Alfred could save a version to another branch than the one it showed, when a second window or the command line had changed the branch. Now it refuses, shows the new branch and keeps your message.
- Versions made outside the window now appear in Alfred.
- A damaged review could let the automatic clean-up remove autosaves that only this review kept. Now the clean-up removes nothing.
- After F5, the comparison in Alfred could stay empty.
- Butler and Alfred no longer save or change the hidden folders of Git, Mercurial and Subversion. Versions of older releases may still hold a copy of `.git`. If an access key was written in its settings, replace that key.
- On Windows, a file whose name changed only in letter case could go missing after a change of the branch.
- On Linux and macOS, links were not restored.
- When `butler update` of 1.1.0 failed in the middle of the exchange, `butler.exe` could be missing. If this happens during the update to 1.2.0, download Butler again; your projects are not touched.

### Known limits
- Alfred cannot send or get versions yet; use `butler push` and `butler pull`.
- The installers are not code-signed, so Windows can show a warning.
- The check for personal data reads DICOM headers and CSV column names only.

## Alfred 1.2.2 (2026-12-23)

### Fixed
- Alfred did not wait for the answer to its questions (versions 1.0.0 to 1.2.1). "Go back to this version" with replace overwrote changes that were not saved as a version, also when you chose Cancel, and a branch change with unsaved changes went ahead before the answer. Alfred now waits, and Cancel changes nothing.

## Alfred 1.2.1 (2026-12-22)

### Fixed
- Clicking a version in the timeline opened the version just older than it, so "Go back to this version" could restore the wrong version. Nothing was lost; every version stays in history.

## Butler 1.1.0 and Alfred 1.2.0 (2026-12-22)

### Added
- Update checks in both. Each start checks the project site for a newer version (turn off with `butler config set update.auto_check false` or in Alfred Settings). Nothing is installed without your consent.
- `butler update` (with `--check` and `--yes`) downloads, verifies and replaces the command-line tool.
- Alfred Settings > Updates: Check now, release notes, Download and install.
- Every update is verified against the project's signing key before it is installed; the CLI also checks the SHA-256 and a signed version number.

### Changed
- All crates are now 1.1.0. Alfred is 1.2.0.
- Clearer errors when an update download fails.

## Alfred 1.1.0 (2026-12-22)

Desktop app only; the Butler command line stays at 1.0.0.

### Added
- Black (OLED) theme.
- Theme and language are saved in the user settings (`gui.theme`, `gui.language`) and survive a restart.
- Line icons for file types, a status bar with repository and branch, the butler icon on the About screen.
- A "Send feedback" link to an anonymous-or-named feedback form.

### Changed
- Push and pull are shown as coming soon: disabled, with a hint you can reach by keyboard.
- The language selector meets WCAG AA contrast in light, dark and OLED.
- Clearer type scale and more space inside framed controls.

## 1.0.0

First production release. The command line stays `butler`; the desktop window is now named Alfred.

### Added
- Alfred: new name, icon and branding, new screens, a light and a dark theme, and Windows installers (setup and MSI).
- Release builds of `butler` for Windows x64, with `SHA256SUMS.txt`.
- README, `CONTRIBUTING.md`, this changelog and an enriched project site.

### Changed
- Licence is now MIT OR Apache-2.0 (was proprietary).
- Repository moved to https://github.com/M-Kalanithi-14/butler.

### Known gaps
- The usability test of Alfred with five students (M11 A2) is not done.
- A native speaker has not checked the Hindi and Tamil text.
- Idle memory of Alfred is about 400 MB, against a target of 150 MB.
- The installers are not code-signed.
- Binaries are for Windows only; build from source elsewhere.
- Changes in a new, uncommitted source are not shown as made via a proxy.

## 0.1.0

Milestones M0 to M12: store, history, adapters, diff, branches and merge, remotes, provenance, autosave, review, clinical profile, desktop app and Git export.

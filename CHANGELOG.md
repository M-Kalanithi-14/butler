# Changelog

> [!WARNING]
> **Known problems that are not repaired yet** (Butler 1.0.0 and 1.1.0, Alfred 1.0.0 to 1.2.2). This is not a new release.
> - Use `butler clone` and `butler pull` only with folders from people you trust. A harmful remote folder can place files in the hidden `.git` and `.butler` folders of your project. This can start foreign programs on your computer.
> - Butler and Alfred also save the hidden `.git` folder. Do not use them in a folder that is also a Git repository. Before you save the first version, make a file named `.butlerignore` with the line `.git/`. This does not help when `.git` is already saved.
> - A file name that changes only in letter case on one branch can go missing on Windows after you change the branch. Run `butler status`, do not save a version, then run `butler restore <file>`.
> - On Linux and macOS (only when built from the source code), `butler lock` gives write permission to all users of the computer. After each lock, run `chmod go-w <file>`.
>
> Butler 1.2.0 and Alfred 1.3.0 will repair them. Details: https://m-kalanithi-14.github.io/butler/docs/releases.html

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

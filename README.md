<p align="center">
  <img src="assets/icon/butler-1024.png" width="96" alt="Butler icon">
</p>

# Butler and Alfred

[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](https://github.com/M-Kalanithi-14/butler#licence)
[![CI](https://github.com/M-Kalanithi-14/butler/actions/workflows/ci.yml/badge.svg)](https://github.com/M-Kalanithi-14/butler/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/M-Kalanithi-14/butler)](https://github.com/M-Kalanithi-14/butler/releases/latest)

One version history for every file in a project folder.

> [!WARNING]
> **Update Butler 1.0.0 and 1.1.0, and Alfred 1.0.0 to 1.2.2.** They have faults that Butler 1.2.0 and Alfred 1.3.0 repair:
>
> - `butler clone` and `butler pull` from a harmful remote folder can place files in the hidden `.git` folder. This can start foreign programs on your computer.
> - `butler gc` can delete saved versions when it cannot read the hidden folder `.butler/refs`.
> - Butler and Alfred save the hidden `.git` folder, so Git can lose its newest commits.
> - On Windows, a file whose name changed only in letter case can be missing after you change the branch.
> - On Linux and macOS, a lock gives write permission to every user of the computer (only programs built from the source code).
>
> **How to update:** run `butler update`, or in Alfred open Settings > Updates. If Scoop installed them, run `scoop update`, then `scoop update butler alfred`. Butler 1.0.0, Alfred 1.0.0 and Alfred 1.1.0 have no update function: [download the newest version](https://m-kalanithi-14.github.io/butler/#download). Details: https://m-kalanithi-14.github.io/butler/docs/releases.html
>
> **Butler 1.0.0 to 1.2.0: use `butler clone` and `butler pull` only with shared folders where you trust every person who can change them.** A harmful shared folder can place files outside your project folder, or in the hidden `.butler` folder. With `butler pull`, it can also replace files that are already there. Such files can start foreign programs on your computer. Comparing versions can also start a program that somebody else chose. The next version of Butler will repair these faults. In Alfred 1.1.0 and later, Get is switched off, so Alfred itself cannot bring in files from a shared folder. **All versions up to Butler 1.2.0 and Alfred 1.3.0: do not open a project folder from a person you do not trust.** Changing the branch in such a folder can place files outside your project. Do not compare versions in it either. (Updated 25 December 2026.)
>
> **Clinical profile, all versions up to Butler 1.2.0 and Alfred 1.3.0: the audit log misses some actions.** These leave no line: delete a tag or milestone, rename or change a branch, a merge that only moves the branch forward, pull, push and stash. Write them down by hand until a later version repairs this. Other projects are not affected.
>
> **Installed with Scoop: do not use the update button of Alfred 1.2.0 to 1.3.0.** It installs a second Alfred, and the copy from Scoop stays old. Use `scoop update alfred`. In Butler 1.1.0, `butler update` replaces the file without telling Scoop or winget; use `scoop update butler`. Butler 1.2.0 repairs this for Butler.

**Butler** is the engine and the command line. **Alfred** is the desktop window that sits on top of it. Both are one Rust program family: Alfred calls the same engine as `butler`, in the same process.

Butler saves each version of a folder and shows what changed in a way that fits the file type: paragraphs in a Word file, rows in a CSV, tags in a DICOM image. It is a single Rust program with a command line and a desktop window.

Site and docs: https://m-kalanithi-14.github.io/butler/

```console
$ butler commit -m "First draft of methods"
[b6207d2bb0ab] 2 files, 9 new objects
$ butler milestone draft-1 -m "sent to supervisor"
Milestone draft-1 at b6207d2bb0ab

# edit thesis.docx and samples.csv
$ butler diff
modified samples.csv (csv)
  + row=2 [row]
      + {"id":"2","mass_g":"5.1"}
modified thesis.docx (docx)
  ~ block=2 [paragraph]
      - Samples were stored at 4 degrees for two days.
      + Samples were stored at -20 degrees for seven days.
  + block=4 [paragraph]
      + Results are reported as mean and SD.
```

The session above is real output from Butler 1.2.0. One reminder about locks is left out.

## Alfred

Alfred shows a folder's changes with an icon for each file type, saves versions, browses the timeline, shows diffs, restores files, locks, pushes, pulls and reviews. The text is in English, Tamil and Hindi. No native speaker has checked the Tamil and Hindi text yet, so Alfred shows a warning while one of them is in use. There is a light and a dark theme.

| | |
| --- | --- |
| ![Welcome](docs/img/readme-welcome.png) | ![Changes](docs/img/readme-changes.png) |
| ![Versions](docs/img/readme-versions.png) | ![Diff](docs/img/readme-diff.png) |
| ![Branches](docs/img/readme-branches.png) | ![Settings](docs/img/readme-settings.png) |

![Dark theme](docs/img/readme-dark.png)


## What it does

| Area | What you get |
| --- | --- |
| Formats | Adapters for docx, xlsx, pptx, pdf, images, DICOM, CSV, JSON, notebooks and text. Any other file is stored whole and shown as binary. [How each type is saved and compared](https://m-kalanithi-14.github.io/butler/file-types/). |
| Storage | Content-defined chunks and a zip-aware chunker. Ten saves of a Word file with 750 KB of images, one word changed each time, take 1,387,376 bytes. Whole-file copies take 5,069,272. |
| History | Commit, log, show, restore, branches, merge, milestones and tags. `search` finds text in every version, also inside Word, Excel and PowerPoint files. `blame` shows who last changed each part. `graph` draws the branches as a picture. `fsck` checks the repository. |
| Undo | `revert` undoes a version with a new one, `pick` copies one version from another branch, `stash` puts changes aside, `commit --amend` corrects the last version. `recover` puts the folder back after a stop part-way, for example a power cut. |
| Sharing | Push and pull through a plain folder, with packs, advisory locks and `gc`. |
| Research | `run` records a command with its inputs and outputs. Export PROV-O (JSON-LD or Turtle) and RO-Crate. |
| Checked work | ed25519 signatures, reviews on a version, a clinical profile with a reason for change, a de-identification check and a hash-chained audit log. |
| Leaving | `export git` writes a Git repository, with large files as LFS pointers. |
| Autosave | `watch` saves to a hidden branch while you edit. `autosaves` lists them and gets files back. Old ones are deleted after 30 days, or a time that you choose. `squash-autosave` turns the saves into one commit. |
| Desktop app | Tauri window in English, Tamil and Hindi, with a guided tour, a merge screen and a branch graph. It calls the same engine in the same process. |
| Updates | Butler and Alfred check for a new version and install only files with the project's signature. You choose: off, tell me, download, or install. |

## Install

On Windows, one line in PowerShell installs Butler for you only, without administrator rights:

```powershell
irm https://m-kalanithi-14.github.io/butler/install.ps1 | iex
```

With Alfred too:

```powershell
& ([scriptblock]::Create((irm https://m-kalanithi-14.github.io/butler/install.ps1))) -Alfred
```

Or get the newest version from the [download part of the website](https://m-kalanithi-14.github.io/butler/#download), or take the files directly. This is Butler 1.2.0 and Alfred 1.3.0:

| File | For |
| --- | --- |
| [`Butler_1.2.0_x64-setup.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.2.0/Butler_1.2.0_x64-setup.exe) | Butler installer with a window, recommended, Windows x64 |
| [`butler-1.2.0-windows-x64.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.2.0/butler-1.2.0-windows-x64.exe) | The `butler` command line as a plain program, Windows x64 |
| [`Alfred_1.3.0_x64-setup.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.3.0/Alfred_1.3.0_x64-setup.exe) | Alfred installer, Windows x64 |
| [`Alfred_1.3.0_x64_en-US.msi`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.3.0/Alfred_1.3.0_x64_en-US.msi) | Alfred MSI package, Windows x64 |
| [`SHA256SUMS.txt`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.2.0/SHA256SUMS.txt) | Checksums for all files |

Older versions are archived. Do not use them.

The installers are not code-signed, so Windows SmartScreen may warn. Check the SHA-256 sum first. On other systems, build from source.

## Quick start

```console
butler init my-project
cd my-project
butler commit -m "First version"
butler log
```

Or open the folder in Alfred and press Save version.

## Build and run

You need the Rust toolchain pinned in `rust-toolchain.toml`.

```console
cargo build --release -p butler-cli
./target/release/butler --version
./target/release/butler init my-project
```

The desktop app is outside the root workspace, because it needs a web view (WebView2 on Windows, system web libraries on Linux):

```console
cd crates/butler-gui/src-tauri
cargo run
```

## Commands

Every command prints an example with `--help`. Add `--json` for one JSON document on stdout.

| Group | Commands |
| --- | --- |
| Basics | `init` `commit` `status` `log` `show` `diff` `restore` `config` `whoami` |
| Find | `search` `blame` `graph` |
| Undo | `revert` `pick` `stash` `recover` |
| Branches | `branch` `switch` `merge` `resolve` `milestone` `tag` |
| Remotes | `remote` `push` `pull` `clone` `lock` `unlock` `locks` `gc` `fsck` |
| Research | `run` `rerun` `export prov` `export rocrate` `export git` |
| Review | `keys` `verify` `review` `audit` `profile` |
| Autosave | `watch` `autosaves` `squash-autosave` |
| Program | `update` `shell` `adapters` |

## Checks

```console
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo test -p butler-cli --features test-hooks
cargo deny check
```

## Architecture

A Cargo workspace under `crates/`: `butler-core` (engine), `butler-store` (objects, packs), `butler-chunker`, `butler-adapters` and `butler-adapter-proto` (file formats), `butler-remote`, `butler-prov`, `butler-policy`, `butler-shell` (File Explorer menu), `butler-types`, `butler-cli` (the `butler` binary) and `butler-gui` (Alfred, a Tauri app). See `SPEC.md` section 5.

## Documents

- `docs/guide/` is the beginner's guide: start with `index.md`. `alfred-first-steps.md` and `butler-first-steps.md` take ten minutes each; `commands.md` and `alfred.md` explain everything. The same guide is on the [website](https://m-kalanithi-14.github.io/butler/docs/).
- `site/` holds the public site. `python site/build.py` builds it into `site/dist`.

## Status

The newest versions are Butler 1.2.0 and Alfred 1.3.0 (24 December 2026), with downloads for Windows. What changed and the known limits are in `CHANGELOG.md`. Still open: installers for Linux, the usability test of the desktop app and a native-speaker check of the Tamil and Hindi text.

## Contributing

See `CONTRIBUTING.md`.

## Contributors

- [MK](https://github.com/M-Kalanithi-14): author and maintainer
- [Claude](https://claude.ai) (Anthropic): co-author of the code, tests and documentation, credited with `Co-authored-by` on commits

## Licence

MIT OR Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`. Copyright (c) 2026 MK.

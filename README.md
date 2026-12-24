<p align="center">
  <img src="assets/icon/butler-1024.png" width="96" alt="Butler icon">
</p>

# Butler and Alfred

[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](https://github.com/M-Kalanithi-14/butler#licence)
[![CI](https://github.com/M-Kalanithi-14/butler/actions/workflows/ci.yml/badge.svg)](https://github.com/M-Kalanithi-14/butler/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/M-Kalanithi-14/butler)](https://github.com/M-Kalanithi-14/butler/releases/latest)

One version history for every file in a project folder.

> [!WARNING]
> **Known problems in published versions.** The newest versions (Butler 1.1.0 and Alfred 1.2.2) have faults that are not repaired yet. Butler 1.2.0 and Alfred 1.3.0 will repair them.
>
> - **Use `butler clone` and `butler pull` only with folders from people you trust.** A harmful remote folder can place files in the hidden `.git` and `.butler` folders of your project. This can start foreign programs on your computer. Butler 1.2.0 will repair this.
> - **Do not use Butler or Alfred in a folder that is also a Git repository.** They also save the hidden `.git` folder, and an older `.git` can be put back when you change the branch or go back to an older version. Git can then lose its newest commits. Before you save the first version, make a file named `.butlerignore` with the line `.git/`. This does not help when `.git` is already saved in a version. Then keep a copy of `.git` in another place first.
> - **A file name that changes only in letter case** (for example Report.txt to report.txt) on one branch: on Windows, after you change to a branch that has the other spelling, the file is missing in the folder. The saved version is not damaged. Run `butler status`, do not save a version, and run `butler restore <file>` to get the file back.
> - **On Linux and macOS, a locked file can be changed by every user of the computer.** This concerns only programs that you built from the source code. After each `butler lock <file>`, run `chmod go-w <file>`.
>
> Older Alfred versions (1.0.0 to 1.2.1) also had faults that are repaired. Update to the newest versions. See the list of releases and the way to update: https://m-kalanithi-14.github.io/butler/docs/releases.html

**Butler** is the engine and the command line. **Alfred** is the desktop window that sits on top of it. Both are one Rust program family: Alfred calls the same engine as `butler`, in the same process.

Butler saves each version of a folder and shows what changed in a way that fits the file type: paragraphs in a Word file, rows in a CSV, tags in a DICOM image. It is a single Rust program with a command line and a desktop window.

Site and docs: https://m-kalanithi-14.github.io/butler/

```console
$ butler commit -m "First draft of methods"
[8df04a36ac63] 2 files, 8 new objects
$ butler milestone draft-1 -m "sent to supervisor"
Milestone draft-1 at 8df04a36ac63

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

The session above is real output from the 0.1.0 build.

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
| History | Commit, log, show, restore, branches, merge, milestones and tags. `fsck` checks the repository. |
| Sharing | Push and pull through a plain folder, with packs, advisory locks and `gc`. |
| Research | `run` records a command with its inputs and outputs. Export PROV-O (JSON-LD or Turtle) and RO-Crate. |
| Checked work | ed25519 signatures, reviews on a version, a clinical profile with a reason for change, a de-identification check and a hash-chained audit log. |
| Leaving | `export git` writes a Git repository, with large files as LFS pointers. |
| Autosave | `watch` saves to a hidden branch while you edit. `squash-autosave` turns the saves into one commit. |
| Desktop app | Tauri window in English, Tamil and Hindi. It calls the same engine in the same process. |

## Install

Get the newest version from the [download part of the website](https://m-kalanithi-14.github.io/butler/#download), or take the files directly. This is Butler 1.1.0 and Alfred 1.2.2:

| File | For |
| --- | --- |
| [`butler-1.1.0-windows-x64.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.1.0/butler-1.1.0-windows-x64.exe) | The `butler` command line, Windows x64 |
| [`Alfred_1.2.2_x64-setup.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.2.2/Alfred_1.2.2_x64-setup.exe) | Alfred installer, Windows x64 |
| [`Alfred_1.2.2_x64_en-US.msi`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.2.2/Alfred_1.2.2_x64_en-US.msi) | Alfred MSI package, Windows x64 |
| [`SHA256SUMS.txt` (Butler)](https://github.com/M-Kalanithi-14/butler/releases/download/v1.1.0/SHA256SUMS.txt) | Checksums for the Butler file |
| [`SHA256SUMS.txt` (Alfred)](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.2.2/SHA256SUMS.txt) | Checksums for the Alfred files |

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
| Branches | `branch` `switch` `merge` `resolve` `milestone` `tag` |
| Remotes | `remote` `push` `pull` `clone` `lock` `unlock` `locks` `gc` `fsck` |
| Research | `run` `rerun` `export prov` `export rocrate` `export git` |
| Review | `keys` `verify` `review` `audit` `profile` |
| Autosave | `watch` `squash-autosave` |

## Checks

```console
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo test -p butler-cli --features test-hooks
cargo deny check
```

## Architecture

A Cargo workspace under `crates/`: `butler-core` (engine), `butler-store` (objects, packs), `butler-chunker`, `butler-adapters` and `butler-adapter-proto` (file formats), `butler-remote`, `butler-prov`, `butler-policy`, `butler-types`, `butler-cli` (the `butler` binary) and `butler-gui` (Alfred, a Tauri app). See `SPEC.md` section 5.

## Documents

- `docs/guide/` is the beginner's guide: start with `index.md`, then `first-steps.md`, `commands.md` and `alfred.md`.
- `site/` holds the public site. `python site/build.py` builds it into `site/dist`.

## Status

Milestones M0 to M12 are built and released as 1.0.0. Known gaps are in `CHANGELOG.md`. Still open: the usability test of the desktop app and a native-speaker check of the Tamil and Hindi text.

## Contributing

See `CONTRIBUTING.md`.

## Contributors

- [MK](https://github.com/M-Kalanithi-14): author and maintainer
- [Claude](https://claude.ai) (Anthropic): co-author of the code, tests and documentation, credited with `Co-authored-by` on commits

## Licence

MIT OR Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`. Copyright (c) 2026 MK.

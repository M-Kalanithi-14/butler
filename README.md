<p align="center">
  <img src="assets/icon/butler-1024.png" width="96" alt="Butler icon">
</p>

# Butler and Alfred

[![Licence: MIT OR Apache-2.0](https://img.shields.io/badge/licence-MIT%20OR%20Apache--2.0-blue)](https://github.com/M-Kalanithi-14/butler#licence)
[![CI](https://github.com/M-Kalanithi-14/butler/actions/workflows/ci.yml/badge.svg)](https://github.com/M-Kalanithi-14/butler/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/M-Kalanithi-14/butler)](https://github.com/M-Kalanithi-14/butler/releases/latest)

One version history for every file in a project folder.

> [!WARNING]
> **Update Butler 1.0.0 to 1.2.0 and Alfred 1.0.0 to 1.3.0.** Butler 1.2.1 and Alfred 1.3.1 fix two security faults:
>
> - A saved version from a shared folder or a project someone gave you could put files outside your project or inside `.butler`. `butler pull` could also replace existing files.
> - Comparing versions could run a PDF program chosen by the project or an add-on reader whose files changed after you approved it.
>
> **Earlier repairs.** Butler 1.2.0 and Alfred 1.3.0 fixed these faults in older versions:
>
> - `butler clone` and `butler pull` from a harmful remote folder can place files in the hidden `.git` folder. This can start foreign programs on your computer.
> - `butler gc` can delete saved versions when it cannot read the hidden folder `.butler/refs`.
> - Butler and Alfred save the hidden `.git` folder, so Git can lose its newest commits.
> - On Windows, a file whose name changed only in letter case can be missing after you change the branch.
> - On Linux and macOS, a lock gives write permission to every user of the computer (only programs built from the source code).
>
> **How to update:** run `butler update`, or in Alfred open Settings > Updates. If Scoop installed them, run `scoop update`, then `scoop update butler alfred`. Butler 1.0.0, Alfred 1.0.0 and Alfred 1.1.0 have no update function: [download the newest version](https://m-kalanithi-14.github.io/butler/#download). Details: https://m-kalanithi-14.github.io/butler/docs/releases.html
>
> **Clinical audit gaps repaired in Butler 1.3.0 and Alfred 1.4.0.** Up to Butler 1.2.1 and Alfred 1.3.1, these actions leave no line: delete a tag or milestone, rename or change a branch, a merge that only moves the branch forward, pull, push and stash. The repair covers new actions only. On older versions, keep a separate record. Other projects are not affected.
>
> **Installed with Scoop: do not use the update button of Alfred 1.2.0 to 1.3.1.** It installs a second Alfred, and the copy from Scoop stays old. Use `scoop update alfred`. In Butler 1.1.0, `butler update` replaces the file without telling Scoop or winget; use `scoop update butler`. Butler 1.2.0 repairs this for Butler.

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
irm https://m-kalanithi-14.github.io/butler/install-alfred.ps1 | iex
```

Download Butler 1.3.0 and Alfred 1.4.0 from the [website](https://m-kalanithi-14.github.io/butler/#download) or choose a file below.

| File | For |
| --- | --- |
| [`Butler_1.3.0_x64-setup.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/Butler_1.3.0_x64-setup.exe) | Butler installer with a window, recommended, Windows x64 |
| [`butler-1.3.0-windows-x64.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/butler-1.3.0-windows-x64.exe) | Plain Butler executable for Scoop, winget and portable use, Windows x64 |
| [`Alfred_1.4.0_x64-setup.exe`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.4.0/Alfred_1.4.0_x64-setup.exe) | Alfred installer, Windows x64 |
| [`Alfred_1.4.0_x64_en-US.msi`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.4.0/Alfred_1.4.0_x64_en-US.msi) | Alfred MSI package used by Scoop, Windows x64 |
| [`install.sh`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/install.sh) | Butler for your Linux account, with optional Alfred (`sh install.sh --alfred`) |
| [`butler_1.3.0-1_amd64.deb`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/butler_1.3.0-1_amd64.deb) | Butler for Debian, Ubuntu and Mint |
| [`alfred-butler_1.4.0_amd64.deb`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.4.0/alfred-butler_1.4.0_amd64.deb) | Alfred for Debian, Ubuntu and Mint |
| [`butler-1.3.0-1.x86_64.rpm`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/butler-1.3.0-1.x86_64.rpm) | Butler for Fedora and openSUSE |
| [`alfred-butler-1.4.0-1.x86_64.rpm`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.4.0/alfred-butler-1.4.0-1.x86_64.rpm) | Alfred for Fedora and openSUSE |
| [`Alfred_1.4.0_amd64.AppImage`](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.4.0/Alfred_1.4.0_amd64.AppImage) | Standalone Alfred for Linux x86_64 |
| [`butler-1.3.0-linux-x64.tar.gz`](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/butler-1.3.0-linux-x64.tar.gz) | Butler tarball for Linux x86_64 |
| `SHA256SUMS.txt` ([Butler](https://github.com/M-Kalanithi-14/butler/releases/download/v1.3.0/SHA256SUMS.txt), [Alfred](https://github.com/M-Kalanithi-14/butler/releases/download/alfred-v1.4.0/SHA256SUMS.txt)) | Checksums for the downloads |

The Windows installers are not code-signed, so Windows SmartScreen may warn. Check the SHA-256 sum first.

### Linux x86_64

For [your account only](docs/guide/install.md#install-for-yourself), download `install.sh` from the Butler release, read it, then run `sh install.sh` without `sudo`. For everyone, use the signed repository below. **Do not keep both copies.** Remove the old copy before switching.

<details>
<summary>Install for everyone with APT, DNF or Zypper</summary>

In an empty folder, download the repository key and show its fingerprint:

```sh
curl -fsSLo butler-archive-keyring.asc https://m-kalanithi-14.github.io/butler/repo/butler-archive-keyring.asc && gpg --show-keys --with-fingerprint butler-archive-keyring.asc
```

**Stop if the command fails, more than one key appears or the fingerprint differs from** `C045 C2FA 7D6B AAA2 8231 5FF6 7A54 8B97 9CE6 BBB1`. Check it again if asked to trust a key. Run only the commands for your system. Omit `alfred-butler` for the command line alone.

**Debian, Ubuntu or Mint (APT):**

```sh
sudo install -Dm644 butler-archive-keyring.asc /etc/apt/keyrings/butler-archive-keyring.asc &&
echo 'deb [arch=amd64 signed-by=/etc/apt/keyrings/butler-archive-keyring.asc] https://m-kalanithi-14.github.io/butler/repo/apt stable main' | sudo tee /etc/apt/sources.list.d/butler.list &&
sudo apt update && sudo apt install butler alfred-butler
```

**Fedora or openSUSE (RPM):** First check the repository file against [the guide](docs/guide/install.md#fedora-and-opensuse-rpm). Both `gpgcheck=1` and `repo_gpgcheck=1` must be present.

```sh
curl -fsSLo butler.repo https://m-kalanithi-14.github.io/butler/repo/butler.repo && cat butler.repo
```

**Fedora (DNF):**

```sh
sudo rpm --import butler-archive-keyring.asc && sudo install -m644 butler.repo /etc/yum.repos.d/butler.repo && sudo dnf install butler alfred-butler
```

**openSUSE (Zypper):**

```sh
sudo rpm --import butler-archive-keyring.asc && sudo install -m644 butler.repo /etc/zypp/repos.d/butler.repo && sudo zypper refresh butler && sudo zypper install butler alfred-butler
```

Check with `butler --version`. Your package manager handles updates. `butler update` shows the command and leaves the installed file alone.

To remove the programs, run `sudo apt remove butler alfred-butler`, `sudo dnf remove butler alfred-butler` or `sudo zypper remove butler alfred-butler`. Your projects, saved versions and settings stay. To stop getting updates from the repository, remove it separately:

- APT: `sudo rm -f /etc/apt/sources.list.d/butler.list /etc/apt/keyrings/butler-archive-keyring.asc && sudo apt update`
- DNF: `sudo rm -f /etc/yum.repos.d/butler.repo`
- Zypper: `sudo zypper removerepo butler`

</details>

Arch Linux packages (AUR) and a Homebrew tap for Butler on Linux are planned. Neither is available yet.

## Quick start

```console
butler init my-project
cd my-project
butler commit -m "First version"
butler log
```

Or open the folder in Alfred and press Save version.

## Build and run

Install Rust with rustup. `rust-toolchain.toml` follows the stable channel, not a fixed version. On Debian 12 or Ubuntu 22.04, install `build-essential` and `pkg-config`. For Alfred, also install `libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev patchelf`. Allow 2.8 GB of free memory for Alfred and 2 GB for the update tests with `test-hooks`.

Clone the [source repository](https://github.com/M-Kalanithi-14/butler) and run these commands from its root:

```console
cargo build --release -p butler-cli
./target/release/butler --version
./target/release/butler init my-project
```

To use `butler` from any folder, run `cargo install --locked --path crates/butler-cli` and put Cargo's `bin` folder on PATH (`export PATH="$HOME/.cargo/bin:$PATH"` on Linux). For the checks, run `cargo install cargo-deny --locked` and `python -m pip install markdown` in a Python 3.11+ virtual environment. See [Contributing](CONTRIBUTING.md#set-up).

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

Alfred window checks (run one at a time from `crates/butler-gui/tests/window`):

- Locks: `npm run test:locks`
- Restore: `npm run test:restore`

## Architecture

A Cargo workspace under `crates/`: `butler-core` (engine), `butler-store` (objects, packs), `butler-chunker`, `butler-adapters` and `butler-adapter-proto` (file formats), `butler-remote`, `butler-prov`, `butler-policy`, `butler-shell` (File Explorer menu), `butler-types`, `butler-cli` (the `butler` binary) and `butler-gui` (Alfred, a Tauri app). See `SPEC.md` section 5.

## Documents

- `docs/guide/` is the beginner's guide: start with `index.md`. `alfred-first-steps.md` and `butler-first-steps.md` take ten minutes each; `commands.md` and `alfred.md` explain everything. The same guide is on the [website](https://m-kalanithi-14.github.io/butler/docs/).
- `site/` holds the public site. `python site/build.py` builds it into `site/dist`.

## Status

Butler 1.3.0 and Alfred 1.4.0 (1 January 2027) are available for Windows and, for the first time, [Linux](docs/guide/install.md#install-on-linux). Both now record more actions in the clinical audit log. See `CHANGELOG.md` for details. Still open: the usability test of the desktop app and a native-speaker check of the Tamil and Hindi text.

## Contributing

See `CONTRIBUTING.md`.

## Contributors

- [MK](https://github.com/M-Kalanithi-14): author and maintainer
- [Claude](https://claude.ai) (Anthropic): co-author of the code, tests and documentation, credited with `Co-authored-by` on commits
- [OpenCode](https://opencode.ai): co-author of the code, tests and website, credited with `Co-authored-by` on commits

## Credits

- [ElevenLabs](https://elevenlabs.io): voice of Alfred on the website (generated on the free plan).

## Licence

MIT OR Apache-2.0, at your option. See `LICENSE-MIT` and `LICENSE-APACHE`. Copyright (c) 2026 MK.

For the website voice recordings, see [site/voice/NOTICE.md](site/voice/NOTICE.md).

For third-party licence texts, look for `Butler-THIRD-PARTY.txt` or `Alfred-THIRD-PARTY.txt` in the package or among the [release downloads](https://github.com/M-Kalanithi-14/butler/releases). Earlier releases do not include these files.

To build the notices before packaging, run `python .github/notices.py --download Butler Alfred` with Python 3.11 or newer. This checks the pinned cargo-about download and both lockfiles. For a local Tauri installer or AppImage, pass `--config tauri.notices.conf.json` to `cargo tauri build`.

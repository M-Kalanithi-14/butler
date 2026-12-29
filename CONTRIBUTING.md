# Contributing

Thanks for helping. Butler is the engine and command line; Alfred is the desktop window.

## Set up

Install Rust with rustup. `rust-toolchain.toml` follows `stable`, not a fixed compiler version. For Alfred use WebView2 on Windows. On Ubuntu 22.04 or Debian 12, install the build tools and system libraries:

```sh
sudo apt update
sudo apt install build-essential pkg-config curl file libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev libssl-dev patchelf python3-venv
```

From the repository root, install the licence checker and the website tools (Python 3.11 or newer). On Windows, activate the environment with `.venv\Scripts\Activate.ps1` instead.

```sh
cargo install cargo-deny --locked
python3 -m venv .venv
. .venv/bin/activate
python -m pip install markdown
```

The update tests use `openssl` on PATH to generate a temporary self-signed certificate for a local HTTPS server. Allow about 2 GB of free memory for `cargo test -p butler-cli --features test-hooks --test update` and 2.8 GB for the Alfred build. See [Build and run](README.md#build-and-run) to put Butler on your PATH.

```console
cargo build --all
cargo test --all
cd crates/butler-gui/src-tauri && cargo run   # Alfred, outside the root workspace on purpose
```

## Before you open a pull request

```console
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all
cargo deny check
python site/build.py   # only if you changed site/ or docs/
```

## Rules

- `SPEC.md` is the source of truth. If your change differs from it, say why in the pull request.
- Work on a branch and open a pull request against `main`. The `main` branch is protected.
- Keep a change small and give it a test. Do not commit personal data or real patient files; use made-up samples.
- Use British English in text and docs.
- By contributing you agree that your work is licensed under MIT OR Apache-2.0, as the rest of the project.

## Reporting a problem

Open an issue with the command you ran, its output, the `butler --version` and your operating system.

## Site feedback

The site reads `site/reviews.json`, an array of quote cards. It ships as `[]`. Add an entry only with the author's permission, from a feedback issue that ticked the quote box. Each entry has this shape:

```json
{"quote": "The text to show", "name": "Optional name", "role": "Optional role", "source_url": "https://example.org/optional-https-link"}
```

Only `quote` is required. `source_url` must start with `https://`; other values are not linked.

# Contributing

Thanks for helping. Butler is the engine and command line; Alfred is the desktop window.

## Set up

Install the Rust toolchain pinned in `rust-toolchain.toml`. For Alfred you also need WebView2 (Windows) or the system web libraries (Linux).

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

# Alfred window test (M11 A1, NFR-2)

Drives the release Alfred window over CDP, asserts each step and writes screenshots to `docs/img/`. Not part of `cargo test`. Windows only.

```
cd crates/butler-gui/src-tauri && cargo build --release   # once
cd ../tests/window && npm install && npm test
```

- Starts `src-tauri/target/release/butler-desktop.exe` (override with `ALFRED_EXE`) with a throw-away WebView2 profile and `--remote-debugging-port=9222`.
- Test repository: `C:\demo\project` (override with `ALFRED_DEMO`), synthetic files only, deleted at the end. Never point it at `tests/samples`.
- Steps: welcome (seeded recent folder), create/open repo, changes, save a version, diff, versions, create + switch branch, carry changes on switch, settings, dark theme.
- Sync buttons: push and pull disabled; the "?" hint gets focus, shows its tip, Escape hides it.
- Contrast: language label and select vs sidebar in light, dark and OLED (text >= 4.5:1, border >= 3:1). Printed as `CONTRAST`.
- OLED: selects Black (OLED), checks `data-theme=oled` and a black body, then restarts Alfred on the same profile and checks the theme again.
- Prints the idle memory (Alfred + its msedgewebview2 children, 8 s after start, no repo) in MB.
- Uses a synthetic author (`Demo User`) through `BUTLER_USER_CONFIG`; your own config is not touched.

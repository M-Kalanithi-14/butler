# Alfred window test (M11 A1, NFR-2)

Drives the release Alfred window over CDP, asserts each step and writes test screenshots to a folder in the temp directory (`ALFRED_IMG` changes it; the pictures of the guide are made by `guide-pictures.mjs`, see "Guide pictures"). Not part of `cargo test`. Windows only.

```
cd crates/butler-gui/src-tauri && cargo build --release   # once
cd ../tests/window && npm install && npm test
```

- Starts `src-tauri/target/release/butler-desktop.exe` (override with `ALFRED_EXE`) with a throw-away WebView2 profile and `--remote-debugging-port=9222`.
- `questions.mjs` has one step that needs a debug build of Alfred (`ALFRED_DEBUG_EXE`, from `cargo build` in `src-tauri`): it slows a step with `BUTLER_ALFRED_TEST_SLOW_WRITE_MS`, which the release build does not have. Without the variable the step is skipped.
- Test repository: `C:\demo\project` (override with `ALFRED_DEMO`), synthetic files only, deleted at the end. Never point it at `tests/samples`.
- Steps: welcome (seeded recent folder), create/open repo, changes, save a version, diff, versions, create + switch branch, carry changes on switch, settings, dark theme.
- Updates: the automatic-check switch persists across a reload; Check now ends with a status (an error while the manifest is unpublished counts).
- Test-only update override: `BUTLER_ALFRED_UPDATE_URL` replaces the update manifest URL, read once at startup. Debug builds only: a release build ignores the variable and always uses the endpoint in `tauri.conf.json`. Only `https://` URLs, or `http://` to `localhost` / `127.0.0.1` (which enables the updater's insecure-transport flag for that run). Anything else is ignored with a warning. The signature check still applies.
- `npm run test:update` (`update-check.mjs`): runs the debug exe (`src-tauri/target/debug/butler-desktop.exe`, override with `ALFRED_DEBUG_EXE`) with `BUTLER_ALFRED_UPDATE_URL` pointing at a local HTTP server that serves a manifest offering 9.9.9. Clicks Check now and asserts `Alfred 9.9.9 is available.`. It never clicks install. Build first with `cargo build` in `src-tauri`.
- Sync buttons: push and pull disabled; the "?" hint gets focus, shows its tip, Escape hides it.
- Contrast: language label and select vs sidebar in light, dark and OLED (text >= 4.5:1, border >= 3:1). Printed as `CONTRAST`.
- OLED: selects Black (OLED), checks `data-theme=oled` and a black body, then restarts Alfred on the same profile and checks the theme again.
- Prints the idle memory (Alfred + its msedgewebview2 children, 8 s after start, no repo) in MB.
- Uses a synthetic author (`Demo User`) through `BUTLER_USER_CONFIG`; your own config is not touched.
- Tour is off in this test (`gui.tour = done` in its throw-away user config); `npm run test:tour` (`tour.mjs`) tests it (SPEC-004 AC-8): step 1 of M on first start, Next/Back, keyboard (Enter, arrows, Tab trapped, Esc), Close and resume after a restart on the same profile, Remind me later, Skip tour, Show the tour again from Settings and About (all 18 steps), a smaller window, Hindi and Tamil counters. It uses port 9223, `C:\demo\tour-project` (override `ALFRED_TOUR_DEMO`), and stops only the processes of its own profile, by PID. Writes `tour.png` to the test shots folder.
- AC-9 (`contrast.mjs`): on every screen (home, changes, save dialog, versions with blame, branches, merge, settings, about) in light, dark and OLED: text >= 4.5 (large text 3), controls with a visible border or fill >= 3 against their background; and the tour popover in all three themes. Printed as `CONTRAST-AA` and `TOUR-CONTRAST` (minimums).
- Screenshots use synthetic folders under `C:\demo` only; check them for personal names or paths before committing.
- Autosave (SPEC-004 AC-14): `npm run test:autosave` (`autosave.mjs`, port 9225, `C:\demo\autosave`, needs `butler.exe` and `examples/make_autosaves.exe` from `CARGO_TARGET_DIR`, default `target`). Runs Alfred with `ALFRED_AUTOSAVE_QUIET_SECS=3` and `ALFRED_AUTOSAVE_POLL_MS=1000` (real defaults: 30 s quiet, 10 s poll): switch, status text, list under Today, look, bring back, copy, save as version, delete, retention text, restart keeps the switch, a file open in Word, `butler watch` running (no double autosave, takeover), change of folder, 200 autosaves in pages of 50, clinical profile. Writes `autosaves.png` and `autosave-switch.png` to the test shots folder.
- `npm run test:idle` (`autosave-idle.mjs`, port 9226): processor and memory of Alfred and its WebView2 processes over 60 s in a folder with 5,000 files, switch off then on. Prints `IDLE-5000-FILES`.
- `autosave.mjs` also needs a Butler built with the test hooks (`cargo build --release -p butler-cli --features test-hooks`, copied aside; point `HOOKS_BUTLER` at it): it runs a real `butler switch` that stops half-way and cannot roll back, and checks the banner on every screen, the plain refusals, the autosave status, and that "Put the folder back" restores the folder byte for byte while other unsaved work stays.
- Waits in `window.mjs` depend on what is on screen (`settled`, `frames`, `calm`), not on time; pictures are taken in a window as tall as the page.
- Language (SPEC history-tools AC-27): `npm run test:language` (`language.mjs`, port 9227, `C:\demo\language-project`): menu order, popup (button, Esc, focus back, held back while the tour runs), the lasting warning on every page and after a restart, contrast in three themes, 1100/800/400 px, English, and the mark set to checked. Pictures go to `LANG_SHOTS`.

## Guide pictures

`npm run guide:pictures` (`guide-pictures.mjs`) makes every picture of the guide in `docs/img`: numbered (round marks in an own layer, drawn only while the picture is taken), each in the light and the dark theme (`n.png` and `n.dark.png`, the same size, 1,085 px wide at most), then `optimize-png.py` (Python with Pillow) shrinks them to a 256-colour palette and prints the size before and after. Nothing is made by hand and nothing is deleted.

- Needs: the debug Alfred (`ALFRED_DEBUG_EXE`: it takes the local update manifest for the picture of the update choices), a Butler built with the test hooks (`HOOKS_BUTLER`), `make_autosaves` built with the hooks (`MAKE_AUTOSAVES_HOOKS`: `cargo build -p butler-gui --example make_autosaves --features butler-core/test-hooks`), `BUTLER_EXE` and `UPDATE_FIXTURE` (`update_fixture`) as for `updates.mjs`. `GUIDE_IMG_OUT` writes somewhere else than `docs/img` (try it there first).
- Repeats byte for byte: the demo folders are made under `C:\demo\guide` by the test-hooks Butler with `BUTLER_TEST_COMMIT_TIME` (a fixed time for every version) and a fixed `core.device_id`; the page clock (`Date`) is fixed to 12 March 2026, 15:00 UTC, and the time zone is UTC; the caret is hidden. A second run changes nothing, unless Alfred, a text or the history changed (the About picture is not used, so the version numbers do not show).
- Port 9230. Stops only its own processes, by PID. The user config is a throw-away file.
- Marks: 24 px circles beside the element (left, right, above or below it), white on dark blue in the light theme and black on yellow in the dark theme (text against fill at least 4.5 : 1, checked when the script starts).
- The window tests (`window.mjs`, `tour.mjs`, `autosave.mjs`, `language.mjs`) no longer write into `docs/img`.


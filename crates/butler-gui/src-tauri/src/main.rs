// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{ipc::Channel, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Every UI request goes to `butler_gui::call`, which calls `butler-core` in this process.
/// It runs off the main thread, so a long request (`status` of a big folder, every few seconds) never freezes the window.
/// Requests that write or change state still run one at a time, as they did on the main thread; only `status`, which
/// only reads, may run beside another request.
#[tauri::command]
async fn call(cmd: String, args: serde_json::Value) -> Result<serde_json::Value, String> {
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let write = butler_gui::is_write(&cmd);
    // a request that writes counts from the moment it is asked until it is done (the window does not close meanwhile);
    // the guard lives in the task, so a cancelled future cannot free it while the task still runs
    let writing = write.then(WritingGuard::new);
    // read after the guard is made: an install that started meanwhile waits for this guard, or this call gives up
    if write && INSTALLING.load(std::sync::atomic::Ordering::SeqCst) {
        return Err(butler_gui::message_for(&args, "update.installing_now"));
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _writing = writing;
        let _turn =
            (cmd != "status").then(|| ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()));
        #[cfg(debug_assertions)]
        if matches!(cmd.as_str(), "commit" | "push" | "pull" | "clone") {
            // test only (not in the release build): makes the save (or Send, Get, Copy) last long enough to close the window during it
            if let Some(ms) = std::env::var("BUTLER_ALFRED_TEST_SLOW_WRITE_MS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
            {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
        }
        butler_gui::call(&cmd, &args)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Set while an update is installed: no new write starts, so the restart cannot end one half-way.
static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Requests that write and have not finished yet (running or waiting for their turn).
static WRITING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

struct WritingGuard;

impl WritingGuard {
    fn new() -> Self {
        WRITING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        WritingGuard
    }
}

impl Drop for WritingGuard {
    fn drop(&mut self) {
        WRITING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Closing the window while a write runs would end the process half-way. The close is held, the window says so
/// (`alfred-closing`), and it closes by itself when the write is done. A second close after 10 s does not wait: the
/// journal of the step puts the folder back at the next start.
fn hold_close(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    use std::sync::atomic::Ordering::SeqCst;
    // When the first close was asked while a write ran. Set once (the window is destroyed when the write ends, so it is
    // never cleared); a close asked 10 s after it does not wait any more.
    static FIRST: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
    if WRITING.load(SeqCst) == 0 {
        if install_on_close(window) {
            api.prevent_close(); // the update is installed now; the installer ends this program
        }
        return;
    }
    let mut first = FIRST.lock().unwrap_or_else(|e| e.into_inner());
    if first.is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(10)) {
        return; // the user insists: close now
    }
    api.prevent_close();
    let _ = window.emit("alfred-closing", ());
    if first.is_none() {
        *first = Some(std::time::Instant::now());
        let w = window.clone();
        std::thread::spawn(move || {
            while WRITING.load(SeqCst) > 0 {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            if !install_on_close(&w) {
                let _ = w.destroy();
            }
        });
    }
}

/// The Alfred version (this crate), shown in About; `version` in butler-gui is the Butler version.
#[tauri::command]
fn alfred_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Test-only manifest URL from `BUTLER_ALFRED_UPDATE_URL`, read once at startup. Debug builds only; only https, or http to localhost.
struct EndpointOverride(Option<tauri::Url>);

/// Release builds always use the endpoint in tauri.conf.json: this code, and the names of the test variables, are not
/// compiled into them.
#[cfg(not(debug_assertions))]
fn endpoint_override() -> Option<tauri::Url> {
    None
}

#[cfg(debug_assertions)]
fn endpoint_override() -> Option<tauri::Url> {
    let url = tauri::Url::parse(&std::env::var("BUTLER_ALFRED_UPDATE_URL").ok()?).ok();
    let local = matches!(
        url.as_ref().and_then(|u| u.host_str()),
        Some("localhost" | "127.0.0.1")
    );
    match url {
        Some(u) if u.scheme() == "https" || (u.scheme() == "http" && local) => Some(u),
        _ => {
            eprintln!(
                "BUTLER_ALFRED_UPDATE_URL ignored: use https, or http to localhost or 127.0.0.1"
            );
            None
        }
    }
}

/// The newer release from the manifest in `tauri.conf.json` (or the test override), or `None` when current.
async fn newer(app: &tauri::AppHandle) -> Result<Option<Update>, String> {
    newer_within(app, None).await
}

async fn newer_within(
    app: &tauri::AppHandle,
    timeout: Option<std::time::Duration>,
) -> Result<Option<Update>, String> {
    let mut builder = app.updater_builder();
    if let Some(t) = timeout {
        builder = builder.timeout(t);
    }
    // Test only (not compiled into release builds): a throw-away public key, so a local manifest signed with a test
    // key can be used.
    #[cfg(debug_assertions)]
    if let Ok(k) = std::env::var("BUTLER_ALFRED_UPDATE_PUBKEY") {
        builder = builder.pubkey(k);
    }
    if let Some(url) = &app.state::<EndpointOverride>().0 {
        builder = builder
            .endpoints(vec![url.clone()])
            .map_err(|e| e.to_string())?;
    }
    builder
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())
}

/// Asks the update manifest only; nothing is downloaded.
#[tauri::command]
async fn update_check(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    // "Check now" starts afresh: a version whose installation failed may be tried again by itself
    if let Ok(d) = butler_gui::update_dir() {
        butler_gui::update_keep::clear_failed(&d);
    }
    // `managed` (the update command) is set for a copy that a package manager placed: the window then shows the
    // command and no install button, as for the choices `download` and `install` (see `update_prepare`).
    Ok(newer(&app).await?.map(
        |u| serde_json::json!({ "version": u.version, "notes": u.body, "managed": managed_copy() }),
    ))
}

/// Only a copy that Alfred itself may replace: not one that Scoop or winget placed (they are told about the news
/// only), and for `install` not one in Program Files. The per-user installer cannot update a machine-wide copy.
fn managed_copy() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    butler_gui::managed_by_package_manager(&exe)
}

fn in_program_files() -> bool {
    std::env::current_exe()
        .map(|e| {
            e.to_string_lossy()
                .replace('\\', "/")
                .to_lowercase()
                .contains("/program files")
        })
        .unwrap_or(false)
}

/// For the choices `download` and `install`: checks for a newer release and keeps the verified download in the
/// user's own folder. Nothing is installed here. Answers the version and the mode, or nothing to do. The signature
/// is checked by the updater while it downloads; the SHA-256 of the kept file is taken then and checked again before
/// any installation (the manifest of Alfred has no SHA-256 of its own).
#[tauri::command]
async fn update_prepare(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    let mode = butler_gui::update_mode().as_str();
    if !matches!(mode, "download" | "install") || std::env::var_os("CI").is_some() {
        return Ok(None);
    }
    let current = env!("CARGO_PKG_VERSION");
    let dir = butler_gui::update_dir()?;
    let found = newer(&app).await?;
    let Some(update) = found.filter(|u| butler_gui::update_keep::is_newer(&u.version, current))
    else {
        butler_gui::update_keep::clear(&dir, None); // up to date, or only an older one is offered: nothing is kept
        return Ok(None);
    };
    if let Some(cmd) = managed_copy() {
        return Ok(Some(
            serde_json::json!({"version": update.version, "mode": "notify", "managed": cmd}),
        ));
    }
    butler_gui::update_keep::clear(&dir, Some(&update.version));
    if butler_gui::update_keep::load(&dir, &update.version, current).is_none() {
        let bytes = update
            .download(|_, _| {}, || {})
            .await
            .map_err(|e| e.to_string())?;
        butler_gui::update_keep::keep(&dir, &update.version, &bytes)?;
    }
    // In Program Files `install` only downloads: the per-user setup cannot replace this copy.
    // A version that failed before is only offered ("Try now"), never installed automatically.
    let mode = if butler_gui::update_keep::failed_before(&dir, &update.version) {
        "failed"
    } else if mode == "install" && in_program_files() {
        "download"
    } else {
        mode
    };
    Ok(Some(
        serde_json::json!({"version": update.version, "mode": mode}),
    ))
}

/// After a restart: what became of an installation that was started, once (the page says so): `done` with the new
/// version, or `failed` (the installer failed or was cancelled; the same version is not tried again by itself).
#[tauri::command]
fn update_report() -> Option<serde_json::Value> {
    use butler_gui::update_keep::Outcome;
    let dir = butler_gui::update_dir().ok()?;
    Some(
        match butler_gui::update_keep::take_installed(&dir, env!("CARGO_PKG_VERSION"))? {
            Outcome::Updated(v) => serde_json::json!({"kind": "done", "version": v}),
            Outcome::NotInstalled(v) => serde_json::json!({"kind": "failed", "version": v}),
        },
    )
}

/// The last steps of an installation: no new write, wait for the ones that run (at most a minute), end the autosave
/// engine, install. The installer ends this process. A failure leaves Alfred as it was (autosave runs again).
async fn finish_install(
    app: &tauri::AppHandle,
    update: &Update,
    bytes: Vec<u8>,
    said: impl Fn(&str) -> String,
    restart: bool,
) -> Result<(), String> {
    use std::sync::atomic::Ordering::SeqCst;
    INSTALLING.store(true, SeqCst);
    let quiet = tauri::async_runtime::spawn_blocking(|| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while WRITING.load(SeqCst) > 0 && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        WRITING.load(SeqCst) == 0
    })
    .await
    .map_err(|e| e.to_string())?;
    if !quiet {
        INSTALLING.store(false, SeqCst);
        return Err(said("update.step_running"));
    }
    let dir = butler_gui::update_dir().ok();
    if let Some(d) = &dir {
        butler_gui::update_keep::mark_installing(d, &update.version);
    }
    let autosave_for = butler_gui::engine::ALFRED.stop_and_wait(std::time::Duration::from_secs(5));
    if let Err(e) = update.install(bytes) {
        INSTALLING.store(false, SeqCst);
        if let Some(d) = &dir {
            butler_gui::update_keep::clear_installing(d);
        }
        // autosave was ended for the install: it runs again for the folder it ran for
        if let Some(repo) = autosave_for {
            butler_gui::autosave_resume(&repo);
        }
        return Err(e.to_string());
    }
    if let Some(d) = &dir {
        butler_gui::update_keep::clear(d, None);
    }
    if restart {
        app.request_restart();
    } else {
        app.exit(0); // installed because the user closed Alfred: it stays closed
    }
    Ok(())
}

/// `install`: when the window is closed and nothing is in use, the kept update is installed. Never while a write runs
/// or a change waits in the open folder (its journal is open), never when Windows is ending the session, never twice.
/// Returns true when the installation started (the close is then held; the installer ends the program).
fn install_on_close(window: &tauri::Window) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static TRIED: AtomicBool = AtomicBool::new(false);
    if butler_gui::update_mode().as_str() != "install"
        || std::env::var_os("CI").is_some()
        || managed_copy().is_some()
        || in_program_files()
        || session_ending()
        || INSTALLING.load(SeqCst)
        || WRITING.load(SeqCst) > 0
        || butler_gui::journal_open()
    {
        return false;
    }
    let current = env!("CARGO_PKG_VERSION");
    let kept = butler_gui::update_dir()
        .ok()
        .and_then(|d| butler_gui::update_keep::ready(&d, current));
    let Some(version) = kept else { return false };
    let failed_before = butler_gui::update_dir()
        .is_ok_and(|d| butler_gui::update_keep::failed_before(&d, &version));
    if failed_before || TRIED.swap(true, SeqCst) {
        return false;
    }
    let (app, w) = (window.app_handle().clone(), window.clone());
    let _ = window.emit("alfred-installing", ());
    tauri::async_runtime::spawn(async move {
        if let Err(e) = install_kept(&app, &version).await {
            install_log(&format!("install on close failed: {e}"));
            // no note is left: an error before the installer starts (no network) is tried again at a later closing
            if WRITING.load(SeqCst) == 0 {
                let _ = w.destroy(); // the update stays kept; the window closes as the user asked
            }
        }
    });
    true
}

/// Checks the kept file once more, directly before the installation, and installs it. The signature is checked again by
/// the updater, which needs the manifest entry for this version; if the release has moved on, nothing is installed.
async fn install_kept(app: &tauri::AppHandle, version: &str) -> Result<(), String> {
    let current = env!("CARGO_PKG_VERSION");
    let dir = butler_gui::update_dir()?;
    let update = newer_within(app, Some(std::time::Duration::from_secs(10)))
        .await?
        .filter(|u| u.version == version)
        .map(|u| u.restart_after_install(false)) // the user closed Alfred: the installer does not open it again
        .ok_or("the release offered now is not the kept one")?;
    let bytes = butler_gui::update_keep::load(&dir, version, current)
        .ok_or("the kept update no longer checks out")?;
    finish_install(
        app,
        &update,
        bytes,
        |k| butler_gui::message_for(&serde_json::Value::Null, k),
        false,
    )
    .await
}

/// True while Windows is logging off or shutting down: nothing is installed then.
#[cfg(windows)]
fn session_ending() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn GetSystemMetrics(index: i32) -> i32;
    }
    // SAFETY: a plain query with no pointers (SM_SHUTTINGDOWN).
    unsafe { GetSystemMetrics(0x2000) != 0 }
}

#[cfg(not(windows))]
fn session_ending() -> bool {
    false
}

/// Runs only after the user clicks. Installs `version` only (the one the user saw); the updater checks the signature (and the file hash) before it installs.
/// A download that was kept (choices `download` and `install`) is used when it checks out; else it is downloaded now.
#[tauri::command]
async fn update_install(
    app: tauri::AppHandle,
    progress: Channel<(usize, Option<u64>)>,
    version: String,
    lang: Option<String>,
) -> Result<(), String> {
    // the user asks (the button, "Try now"): a failure of an earlier try does not count
    if let Ok(d) = butler_gui::update_dir() {
        butler_gui::update_keep::clear_failed(&d);
    }
    let said = |key: &str| butler_gui::message_for(&serde_json::json!({ "lang": lang }), key);
    // A copy of Scoop, winget, a .deb or an .rpm is never installed over from here, whatever the window shows.
    if let Some(cmd) = managed_copy() {
        return Err(said("update.managed")
            .replace("{v}", &version)
            .replace("{cmd}", &cmd));
    }
    let update = newer(&app).await?.ok_or("Alfred is already up to date.")?;
    if update.version != version {
        return Err(format!(
            "The update is now {} (you were shown {}). Check again before installing.",
            update.version, version
        ));
    }
    let current = env!("CARGO_PKG_VERSION");
    if !butler_gui::update_keep::is_newer(&update.version, current) {
        return Err("Alfred will not go back to an older version.".into());
    }
    let kept = butler_gui::update_dir()
        .ok()
        .and_then(|d| butler_gui::update_keep::load(&d, &update.version, current));
    let bytes = match kept {
        Some(b) => b,
        None => {
            let mut done = 0;
            update
                .download(
                    |n, total| {
                        done += n;
                        let _ = progress.send((done, total));
                    },
                    || {},
                )
                .await
                .map_err(|e| e.to_string())?
        }
    };
    finish_install(&app, &update, bytes, said, true).await
}

/// The `--open` / `--history` start arguments, resolved for the window (or an error to show).
#[tauri::command]
fn start_request() -> Result<Option<serde_json::Value>, String> {
    butler_gui::start_request(&std::env::args().collect::<Vec<_>>())
}

/// A window-less message box (user32 directly: no console, no extra crate). Used by the quiet modes.
#[cfg(windows)]
fn message_box(text: &str, error: bool) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    const MB_ICONERROR: u32 = 0x10;
    const MB_ICONINFORMATION: u32 = 0x40;
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (t, c) = (wide(text), wide("Butler"));
    let kind = if error {
        MB_ICONERROR
    } else {
        MB_ICONINFORMATION
    };
    // SAFETY: both buffers are NUL-terminated UTF-16 and live until the call returns; no owner window.
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), kind) };
}

#[cfg(not(windows))]
fn message_box(text: &str, _error: bool) {
    eprintln!("{text}");
}

/// Installer hook failures are appended to `%LOCALAPPDATA%\Alfred\install.log`: the hook shows nothing.
fn install_log_at(dir: &std::path::Path, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("install.log"))?;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    writeln!(f, "{secs} {line}")
}

fn install_log(line: &str) {
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        let _ = install_log_at(&std::path::PathBuf::from(base).join("Alfred"), line);
    }
}

/// Runs an Explorer menu command and exits without opening a window. Returns false when `args` is not one.
/// `--shell-install` / `--shell-uninstall` are run by the installer hooks; `--action save|lock|unlock <path>` by the menu.
fn quiet_mode(args: &[String]) -> bool {
    match args.get(1).map(String::as_str) {
        Some("--shell-install") => {
            if let Err(e) = butler_gui::call("shell_install", &serde_json::Value::Null) {
                install_log(&format!("shell-install failed: {e}"));
            }
        }
        Some("--shell-uninstall") => {
            if let Err(e) = butler_gui::call("shell_uninstall", &serde_json::Value::Null) {
                install_log(&format!("shell-uninstall failed: {e}"));
            }
        }
        Some("--action") if args.len() >= 4 => match butler_gui::quiet_action(&args[2], &args[3]) {
            Ok(text) => message_box(&text, false),
            Err(e) => message_box(&e, true),
        },
        _ => return false,
    }
    true
}

/// Test only (debug assertions, not compiled into release builds): runs the script in `BUTLER_ALFRED_TEST_SCRIPT` in
/// the page once it has loaded, so a CI run without a person can open a folder and save a version.
fn page_script(webview: &tauri::Webview, load: &tauri::webview::PageLoadPayload<'_>) {
    #[cfg(debug_assertions)]
    if matches!(load.event(), tauri::webview::PageLoadEvent::Finished) {
        if let Some(js) = std::env::var_os("BUTLER_ALFRED_TEST_SCRIPT")
            .and_then(|f| std::fs::read_to_string(f).ok())
        {
            let _ = webview.eval(js);
        }
    }
    #[cfg(not(debug_assertions))]
    let _ = (webview, load);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if quiet_mode(&args) {
        return;
    }
    let mut context = tauri::generate_context!();
    let endpoint = endpoint_override();
    if endpoint.as_ref().is_some_and(|u| u.scheme() == "http") {
        // Plain http is refused unless this flag is set; it is set only for a localhost override, not in tauri.conf.json.
        if let Some(updater) = context
            .config_mut()
            .plugins
            .0
            .get_mut("updater")
            .and_then(|v| v.as_object_mut())
        {
            updater.insert("dangerousInsecureTransportProtocol".into(), true.into());
        }
    }
    tauri::Builder::default()
        .manage(EndpointOverride(endpoint))
        .on_page_load(page_script)
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                hold_close(window, api);
            }
        })
        // First plugin: a second start (for example from the Explorer menu) hands its arguments here and exits.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            match butler_gui::start_request(&args) {
                Ok(Some(target)) => {
                    let _ = app.emit("alfred-open", target);
                }
                Err(e) => {
                    let _ = app.emit("alfred-open", serde_json::json!({ "error": e }));
                }
                Ok(None) => {}
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            call,
            alfred_version,
            update_check,
            update_install,
            update_prepare,
            update_report,
            start_request
        ])
        .run(context)
        .expect("the Butler window could not start");
}

#[cfg(test)]
mod tests {
    #[test]
    fn install_log_appends_one_line_per_failure() {
        let dir = std::env::temp_dir().join(format!("alfred-log-{}", std::process::id()));
        super::install_log_at(&dir, "shell-install failed: test").unwrap();
        super::install_log_at(&dir, "second").unwrap();
        let text = std::fs::read_to_string(dir.join("install.log")).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].ends_with(" shell-install failed: test"),
            "{}",
            lines[0]
        );
        assert!(lines[1].ends_with(" second"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

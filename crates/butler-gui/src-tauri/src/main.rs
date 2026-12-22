// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::{ipc::Channel, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Every UI request goes to `butler_gui::call`, which calls `butler-core` in this process.
#[tauri::command]
fn call(cmd: String, args: serde_json::Value) -> Result<serde_json::Value, String> {
    butler_gui::call(&cmd, &args)
}

/// The Alfred version (this crate), shown in About; `version` in butler-gui is the Butler version.
#[tauri::command]
fn alfred_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Test-only manifest URL from `BUTLER_ALFRED_UPDATE_URL`, read once at startup. Debug builds only; only https, or http to localhost.
struct EndpointOverride(Option<tauri::Url>);

fn endpoint_override() -> Option<tauri::Url> {
    // Release builds always use the endpoint in tauri.conf.json.
    if !cfg!(debug_assertions) {
        return None;
    }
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
    let mut builder = app.updater_builder();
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
    Ok(newer(&app)
        .await?
        .map(|u| serde_json::json!({ "version": u.version, "notes": u.body })))
}

/// Runs only after the user clicks. Installs `version` only (the one the user saw); the updater checks the signature (and the file hash) before it installs.
#[tauri::command]
async fn update_install(
    app: tauri::AppHandle,
    progress: Channel<(usize, Option<u64>)>,
    version: String,
) -> Result<(), String> {
    let update = newer(&app).await?.ok_or("Alfred is already up to date.")?;
    if update.version != version {
        return Err(format!(
            "The update is now {} (you were shown {}). Check again before installing.",
            update.version, version
        ));
    }
    let mut done = 0;
    update
        .download_and_install(
            |n, total| {
                done += n;
                let _ = progress.send((done, total));
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    app.request_restart();
    Ok(())
}

fn main() {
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
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            call,
            alfred_version,
            update_check,
            update_install
        ])
        .run(context)
        .expect("the Butler window could not start");
}

// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

/// Every UI request goes to `butler_gui::call`, which calls `butler-core` in this process.
#[tauri::command]
fn call(cmd: String, args: serde_json::Value) -> Result<serde_json::Value, String> {
    butler_gui::call(&cmd, &args)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![call])
        .run(tauri::generate_context!())
        .expect("the Butler window could not start");
}

mod commands;
mod settings;

use commands::Session;
use std::sync::atomic::Ordering;
use tauri::{Manager, WindowEvent};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(Session::default())
        .on_window_event(|window, event| {
            // stop first, so no temporary files stay in the output folder
            if let WindowEvent::CloseRequested { api, .. } = event {
                let session = window.state::<Session>();
                if session.running.load(Ordering::SeqCst) {
                    api.prevent_close();
                    session.closing.store(true, Ordering::SeqCst);
                    session.cancel.store(true, Ordering::SeqCst);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::load_settings,
            commands::set_target,
            commands::set_output,
            commands::set_root_motion,
            commands::collect,
            commands::check,
            commands::convert,
            commands::cancel,
            commands::report,
            commands::open_output,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

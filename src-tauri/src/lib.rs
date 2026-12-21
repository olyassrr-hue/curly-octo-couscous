mod commands;

use relay_core::RelayCore;
use tauri::{Emitter, Manager};

/// Shared application state. The Relay client core lives here and is
/// independent of the webview.
pub struct AppState {
    pub core: RelayCore,
}

/// Entry point used by desktop `main.rs` and by the Tauri iOS runtime.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // The host supplies the platform data directory. The core itself
            // has no OS-path logic, so it also builds for aarch64-apple-ios.
            let data_dir = app.path().app_data_dir()?;
            let core = RelayCore::new(data_dir)?;

            // Forward typed core events to the webview on `core://event`.
            let mut events = core.subscribe();
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    match events.recv().await {
                        Ok(event) => {
                            let _ = handle.emit("core://event", &event);
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });

            app.manage(AppState { core });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::server_summary,
            commands::login,
            commands::sign_up,
            commands::logout,
            commands::open_room,
            commands::load_older,
            commands::send_message,
            commands::edit_message,
            commands::delete_message,
            commands::send_typing,
            commands::send_attachment,
            commands::mark_room_read,
            commands::get_media,
            commands::get_media_bytes,
            commands::create_space,
            commands::create_room,
            commands::start_direct,
            commands::discover,
            commands::join_room,
            commands::leave_room,
            commands::invite_user,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Relay");
}

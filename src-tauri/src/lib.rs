mod commands;

use relay_core::Core;
use tauri::{Emitter, Manager};

/// Shared application state. The standalone core lives here and is independent
/// of the webview. iOS does not use this shell: it calls the core over its C ABI.
pub struct AppState {
    pub core: Core,
}

/// Entry point for the desktop shell.
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            // The host supplies the platform data directory. The core itself
            // has no OS-path logic, so the same crate builds for iOS.
            let data_dir = app.path().app_data_dir()?;
            let core = Core::new(data_dir)?;

            // Restore a saved token session, then open the live socket.
            if let Ok(session) = tauri::async_runtime::block_on(core.bootstrap()) {
                if session.authenticated {
                    core.connect();
                }
            }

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
            commands::configure,
            commands::sign_in,
            commands::sign_out,
            commands::rooms,
            commands::refresh_rooms,
            commands::create_room,
            commands::join_room,
            commands::open_room,
            commands::load_older,
            commands::send_message,
            commands::retry_message,
            commands::send_typing,
            commands::start_call,
            commands::call_action,
            commands::call_state,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Relay");
}

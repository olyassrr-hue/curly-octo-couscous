use base64::{engine::general_purpose::STANDARD, Engine as _};
use relay_core::{
    BootstrapResponse, CoreError, LoginRequest, RoomView, SessionInfo, MAX_UPLOAD_BYTES,
};
use tauri::State;

use crate::AppState;

type CmdResult<T> = Result<T, String>;

fn describe(error: CoreError) -> String {
    error.to_string()
}

#[tauri::command]
pub async fn bootstrap(state: State<'_, AppState>) -> CmdResult<BootstrapResponse> {
    Ok(state.core.bootstrap().await)
}

#[tauri::command]
pub async fn login(
    state: State<'_, AppState>,
    homeserver: String,
    username: String,
    password: String,
) -> CmdResult<SessionInfo> {
    state
        .core
        .login(LoginRequest {
            homeserver,
            username,
            password,
        })
        .await
        .map_err(describe)
}

#[tauri::command]
pub async fn logout(state: State<'_, AppState>) -> CmdResult<()> {
    state.core.logout().await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn open_room(state: State<'_, AppState>, room_id: String) -> CmdResult<RoomView> {
    state.core.open_room(&room_id).await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn load_older(state: State<'_, AppState>, room_id: String) -> CmdResult<bool> {
    state.core.load_older(&room_id).await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn send_message(
    state: State<'_, AppState>,
    room_id: String,
    body: String,
    reply_to: Option<String>,
) -> CmdResult<()> {
    state
        .core
        .send_message(&room_id, &body, reply_to.as_deref())
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn edit_message(
    state: State<'_, AppState>,
    room_id: String,
    event_id: String,
    body: String,
) -> CmdResult<()> {
    state
        .core
        .edit_message(&room_id, &event_id, &body)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn send_typing(
    state: State<'_, AppState>,
    room_id: String,
    typing: bool,
) -> CmdResult<()> {
    state
        .core
        .send_typing(&room_id, typing)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn send_attachment(
    state: State<'_, AppState>,
    room_id: String,
    filename: String,
    mime: String,
    data_base64: String,
) -> CmdResult<()> {
    let data = STANDARD
        .decode(data_base64.as_bytes())
        .map_err(|_| "The selected file could not be read.".to_owned())?;
    if data.len() > MAX_UPLOAD_BYTES {
        return Err("The file is too large. Relay uploads files up to 10 MB.".to_owned());
    }
    state
        .core
        .send_attachment(&room_id, &filename, &mime, data)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn mark_room_read(state: State<'_, AppState>, room_id: String) -> CmdResult<()> {
    state.core.mark_room_read(&room_id).await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn get_media(
    state: State<'_, AppState>,
    room_id: String,
    event_id: String,
) -> CmdResult<String> {
    state
        .core
        .get_media(&room_id, &event_id)
        .await
        .map_err(describe)
}

use base64::{engine::general_purpose::STANDARD, Engine as _};
use relay_core::{
    BootstrapResponse, CoreError, LoginRequest, RoomSummary, RoomView, ServerSummary, SessionInfo,
    SignUpRequest, MAX_UPLOAD_BYTES,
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
pub async fn server_summary(
    state: State<'_, AppState>,
    server: String,
) -> CmdResult<ServerSummary> {
    state.core.server_summary(&server).await.map_err(describe)
}

#[tauri::command]
pub async fn login(
    state: State<'_, AppState>,
    server: String,
    username: String,
    password: String,
) -> CmdResult<SessionInfo> {
    state
        .core
        .login(LoginRequest {
            server,
            username,
            password,
        })
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn sign_up(
    state: State<'_, AppState>,
    server: String,
    username: String,
    password: String,
    display_name: Option<String>,
    invite_code: Option<String>,
) -> CmdResult<SessionInfo> {
    state
        .core
        .sign_up(SignUpRequest {
            server,
            username,
            password,
            display_name,
            invite_code,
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
pub async fn delete_message(
    state: State<'_, AppState>,
    room_id: String,
    event_id: String,
) -> CmdResult<()> {
    state
        .core
        .delete_message(&room_id, &event_id)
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
        return Err("The file is too large. Relay uploads files up to 25 MB.".to_owned());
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

#[tauri::command]
pub async fn create_space(
    state: State<'_, AppState>,
    name: String,
    public: bool,
) -> CmdResult<String> {
    state
        .core
        .create_space(&name, public)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn create_room(
    state: State<'_, AppState>,
    name: String,
    topic: Option<String>,
    space_id: Option<String>,
    public: bool,
) -> CmdResult<String> {
    state
        .core
        .create_room(&name, topic.as_deref(), space_id.as_deref(), public)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn start_direct(state: State<'_, AppState>, user_id: String) -> CmdResult<String> {
    state.core.start_direct(&user_id).await.map_err(describe)
}

#[tauri::command]
pub async fn discover(state: State<'_, AppState>) -> CmdResult<Vec<RoomSummary>> {
    state.core.discover().await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn join_room(state: State<'_, AppState>, room_id: String) -> CmdResult<()> {
    state.core.join_room(&room_id).await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn leave_room(state: State<'_, AppState>, room_id: String) -> CmdResult<()> {
    state.core.leave_room(&room_id).await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn invite_user(
    state: State<'_, AppState>,
    room_id: String,
    user_id: String,
) -> CmdResult<()> {
    state
        .core
        .invite_user(&room_id, &user_id)
        .await
        .map_err(describe)
}

/// Raw attachment bytes. They cross to the webview as binary (an
/// `ArrayBuffer`), not as a giant base64 string.
#[tauri::command(rename_all = "camelCase")]
pub async fn get_media_bytes(
    state: State<'_, AppState>,
    room_id: String,
    event_id: String,
) -> Result<tauri::ipc::Response, String> {
    let (bytes, _mime) = state
        .core
        .get_media_bytes(&room_id, &event_id)
        .await
        .map_err(describe)?;
    Ok(tauri::ipc::Response::new(bytes))
}

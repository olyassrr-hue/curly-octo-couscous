use relay_core::{
    BootstrapResponse, CoreError, CreateRoomRequest, MemberSummary, Message, RoomSummary, RoomView,
    SessionInfo,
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

/// Stores the Supabase project URL and the anon public key.
#[tauri::command(rename_all = "camelCase")]
pub async fn configure(
    state: State<'_, AppState>,
    project_url: String,
    anon_key: String,
) -> CmdResult<bool> {
    state
        .core
        .configure(&project_url, &anon_key)
        .await
        .map_err(describe)
}

/// Makes the anonymous user for this device and saves the display name.
#[tauri::command(rename_all = "camelCase")]
pub async fn sign_in(
    state: State<'_, AppState>,
    project_url: String,
    anon_key: String,
    display_name: String,
) -> CmdResult<SessionInfo> {
    state
        .core
        .sign_in(relay_core::SignInRequest {
            project_url,
            anon_key,
            display_name,
        })
        .await
        .map_err(describe)
}

#[tauri::command]
pub async fn sign_out(state: State<'_, AppState>) -> CmdResult<()> {
    state.core.sign_out().await.map_err(describe)
}

#[tauri::command]
pub async fn rooms(state: State<'_, AppState>) -> CmdResult<Vec<RoomSummary>> {
    Ok(state.core.rooms())
}

#[tauri::command]
pub async fn refresh_rooms(state: State<'_, AppState>) -> CmdResult<Vec<RoomSummary>> {
    state.core.refresh_rooms().await.map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn create_room(
    state: State<'_, AppState>,
    request: CreateRoomRequest,
) -> CmdResult<RoomSummary> {
    state.core.create_room(request).await.map_err(describe)
}

#[tauri::command]
pub async fn join_room(state: State<'_, AppState>, code: String) -> CmdResult<RoomSummary> {
    state.core.join_room(&code).await.map_err(describe)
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
pub async fn members(state: State<'_, AppState>, room_id: String) -> CmdResult<Vec<MemberSummary>> {
    Ok(state.core.members(&room_id))
}

#[tauri::command(rename_all = "camelCase")]
pub async fn send_message(
    state: State<'_, AppState>,
    room_id: String,
    body: String,
) -> CmdResult<Message> {
    state
        .core
        .send_message(&room_id, &body)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn retry_message(
    state: State<'_, AppState>,
    room_id: String,
    client_msg_id: String,
) -> CmdResult<Message> {
    state
        .core
        .retry_message(&room_id, &client_msg_id)
        .await
        .map_err(describe)
}

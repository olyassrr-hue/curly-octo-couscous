use relay_core::{
    BootstrapResponse, CallAction, CallState, CoreError, CreateRoomRequest, Message, RoomSummary,
    RoomView, SessionInfo,
};
use serde_json::Value;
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

#[tauri::command(rename_all = "camelCase")]
pub async fn configure(state: State<'_, AppState>, server_url: String) -> CmdResult<String> {
    state.core.configure(&server_url).await.map_err(describe)
}

/// Token sign-in. There is no password login: the host collects a server
/// address and an access token.
#[tauri::command(rename_all = "camelCase")]
pub async fn sign_in(
    state: State<'_, AppState>,
    server_url: String,
    token: String,
    display_name: Option<String>,
) -> CmdResult<SessionInfo> {
    state
        .core
        .sign_in(relay_core::SignInRequest {
            server_url,
            token,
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
    Ok(state.core.rooms().await)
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
pub async fn send_message(
    state: State<'_, AppState>,
    room_id: String,
    body: String,
    reply_to: Option<String>,
) -> CmdResult<Message> {
    state
        .core
        .send_message(&room_id, &body, reply_to.as_deref())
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

#[tauri::command(rename_all = "camelCase")]
pub async fn send_typing(
    state: State<'_, AppState>,
    room_id: String,
    typing: bool,
) -> CmdResult<()> {
    state.core.send_typing(&room_id, typing).await;
    Ok(())
}

#[tauri::command(rename_all = "camelCase")]
pub async fn start_call(
    state: State<'_, AppState>,
    room_id: String,
    video: bool,
) -> CmdResult<CallState> {
    state
        .core
        .start_call(&room_id, video)
        .await
        .map_err(describe)
}

#[tauri::command(rename_all = "camelCase")]
pub async fn call_action(
    state: State<'_, AppState>,
    call_id: String,
    action: CallAction,
) -> CmdResult<Value> {
    state
        .core
        .apply_call_action(&call_id, action)
        .await
        .map(|call| serde_json::to_value(call).unwrap_or(Value::Null))
        .map_err(describe)
}

#[tauri::command]
pub async fn call_state(state: State<'_, AppState>) -> CmdResult<Option<CallState>> {
    Ok(state.core.call_state().await)
}

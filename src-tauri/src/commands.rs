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

/// Stores the Supabase project URL and the publishable key.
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

/// Signs in with an email address and a password. A new address makes the
/// account. The display name is optional; the app uses the part before `@`.
#[tauri::command(rename_all = "camelCase")]
pub async fn sign_in(
    state: State<'_, AppState>,
    project_url: String,
    anon_key: String,
    email: String,
    password: String,
    display_name: Option<String>,
) -> CmdResult<SessionInfo> {
    state
        .core
        .sign_in(relay_core::SignInRequest {
            project_url,
            anon_key,
            email,
            password,
            display_name: display_name.unwrap_or_default(),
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

/// Sends a picture or a voice note. The webview cannot show the core a file
/// path, so it sends the bytes; this command writes one temporary file, lets
/// the core upload it, and removes it again.
#[tauri::command(rename_all = "camelCase")]
pub async fn send_attachment(
    state: State<'_, AppState>,
    room_id: String,
    file_name: String,
    mime: String,
    data_base64: String,
    duration_ms: Option<i32>,
) -> CmdResult<Message> {
    let mime = mime.to_lowercase();
    let kind = if mime.starts_with("image/") {
        "image"
    } else if mime.starts_with("audio/") {
        "audio"
    } else {
        return Err("Pick a picture or a voice note.".to_owned());
    };

    let bytes = decode_base64(&data_base64)?;
    if bytes.is_empty() {
        return Err("The selected file is empty.".to_owned());
    }

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|value| value.as_millis())
        .unwrap_or(0);
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, tail)| tail)
        .filter(|tail| !tail.is_empty() && tail.len() <= 5)
        .unwrap_or_else(|| if kind == "image" { "jpg" } else { "m4a" });
    let path = std::env::temp_dir().join(format!(
        "relay-{}-{}.{}",
        std::process::id(),
        stamp,
        extension
    ));
    std::fs::write(&path, &bytes).map_err(|error| format!("Could not write the file: {error}"))?;

    let result = state
        .core
        .send_media(&room_id, kind, &path.to_string_lossy(), &mime, duration_ms)
        .await;
    let _ = std::fs::remove_file(&path);
    result.map_err(describe)
}

/// A one-hour link to a stored file.
#[tauri::command(rename_all = "camelCase")]
pub async fn media_url(state: State<'_, AppState>, media_path: String) -> CmdResult<String> {
    state.core.media_url(&media_path).await.map_err(describe)
}

/// Small, strict base64 decoder for the bytes the webview sends.
fn decode_base64(text: &str) -> CmdResult<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let mut buffer: u32 = 0;
    let mut bits: u32 = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' | b' ' | b'\t' => continue,
            _ => return Err("The file data is not valid.".to_owned()),
        } as u32;
        buffer = (buffer << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

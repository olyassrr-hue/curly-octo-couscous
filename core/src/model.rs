use serde::{Deserialize, Serialize};

/// The signed-in person on this phone or computer.
///
/// Saved in `session.json` with mode 0600 on unix, together with the Supabase
/// project URL, the anon key and the refresh token.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub user_id: String,
    pub display_name: String,
    pub project_url: String,
    pub device_id: String,
}

/// Result of asking the core to restore a saved session at startup.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    /// True when a Supabase project is known (signed in or saved).
    pub configured: bool,
    pub authenticated: bool,
    pub session: Option<SessionInfo>,
    /// Rooms from the in-memory cache, so the list shows at once.
    pub rooms: Vec<RoomSummary>,
}

/// One row of the `my_rooms` view.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoomSummary {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
    pub is_private: bool,
    pub is_space: bool,
    /// Code other people type to join this room.
    pub invite_code: String,
    pub member_count: i64,
    pub last_message: Option<String>,
    /// ISO-8601 timestamp of the newest message, or the room creation.
    pub last_activity: Option<String>,
}

/// Body for `create_room`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoomRequest {
    pub name: String,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub is_private: bool,
    #[serde(default)]
    pub is_space: bool,
}

/// A member of a room.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemberSummary {
    pub user_id: String,
    pub display_name: String,
    pub is_own: bool,
}

/// Delivery state of an outgoing message.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SendState {
    Sending,
    Sent,
    Failed,
}

/// What a message carries besides words.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Text,
    Image,
    Audio,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Image => "image",
            Self::Audio => "audio",
        }
    }
}

/// One entry in the message stream.
///
/// Before Supabase acknowledges it, `id` is `local:<client_msg_id>` and the
/// state is `sending`. The saved row replaces it in place by `client_msg_id`.
///
/// A picture or a voice note keeps its file in Storage; `media_path` is the
/// path inside the private bucket `chat-media`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub client_msg_id: String,
    pub room_id: String,
    pub author_id: String,
    pub author_name: String,
    #[serde(default)]
    pub body: String,
    pub created_at: String,
    pub send_state: SendState,
    #[serde(default = "default_media_kind")]
    pub media_kind: String,
    #[serde(default)]
    pub media_path: Option<String>,
    #[serde(default)]
    pub media_duration_ms: Option<i32>,
    /// MIME type of the file, such as `image/jpeg` or `audio/mp4`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// Name the file had on the phone, such as `photo.jpg`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_name: Option<String>,
    /// Ready link to the file, when the database keeps one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_url: Option<String>,
}

fn default_media_kind() -> String {
    "text".to_owned()
}

/// Snapshot returned when a room is opened.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub room_id: String,
    pub messages: Vec<Message>,
    pub members: Vec<MemberSummary>,
}

/// Connection state shown in the app header.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SyncPhase {
    Offline,
    Connecting,
    Connected,
    Error,
}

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

/// One entry in the message stream.
///
/// Before Supabase acknowledges it, `id` is `local:<client_msg_id>` and the
/// state is `sending`. The saved row replaces it in place by `client_msg_id`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub client_msg_id: String,
    pub room_id: String,
    pub author_id: String,
    pub author_name: String,
    pub body: String,
    pub created_at: String,
    pub send_state: SendState,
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

use serde::{Deserialize, Serialize};

/// Signed-in account details shown in the UI.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub user_id: String,
    pub display_name: Option<String>,
    /// Base URL of the Relay server, e.g. `https://chat.example.com`.
    pub server: String,
    pub device_id: String,
}

/// Result of asking the core to restore a saved session at startup.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    pub authenticated: bool,
    pub session: Option<SessionInfo>,
}

/// A joined room or space. Spaces have `is_space = true`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoomSummary {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
    pub avatar_url: Option<String>,
    pub is_space: bool,
    pub is_direct: bool,
    pub is_encrypted: bool,
    pub unread: u64,
    pub mentions: u64,
    pub members: u64,
    pub last_message: Option<String>,
    pub last_activity_ts: Option<u64>,
    /// Spaces that contain this room.
    pub parent_space_ids: Vec<String>,
}

/// A joined member of a room, also used for typing indicators.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemberSummary {
    pub user_id: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub is_own: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AttachmentKind {
    Image,
    Video,
    Audio,
    File,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub kind: AttachmentKind,
    pub filename: String,
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub width: Option<u64>,
    pub height: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplyPreview {
    pub event_id: String,
    pub sender_name: String,
    pub body: String,
    pub attachment_kind: Option<AttachmentKind>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SendState {
    Sending,
    Sent,
    Failed,
}

/// One entry in the message stream. Non-message events (membership, state)
/// are filtered out; deleted and undecryptable messages stay visible.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// Stable item id: the server message id, or `local:<txn>` until the server confirms.
    pub id: String,
    /// Server message id, once known. Required for reply, edit and media fetch.
    pub event_id: Option<String>,
    pub sender_id: String,
    pub sender_name: String,
    pub body: String,
    pub is_emote: bool,
    pub is_edited: bool,
    pub is_own: bool,
    pub timestamp_ms: u64,
    pub reply_to: Option<ReplyPreview>,
    pub attachment: Option<Attachment>,
    pub send_state: SendState,
    pub is_redacted: bool,
    pub is_undecryptable: bool,
}

/// Snapshot returned when a room is opened.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub room_id: String,
    pub messages: Vec<Message>,
    pub members: Vec<MemberSummary>,
}

/// Sync connection state shown in the header.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SyncPhase {
    Connecting,
    Syncing,
    Error,
}

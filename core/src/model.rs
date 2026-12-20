use serde::{Deserialize, Serialize};

/// A stored connection: server address, bearer token and local identity.
///
/// The token is written to `session.json` with mode 0600 on unix. On iOS the
/// app can move it to the Keychain later without changing the core API.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub user_id: String,
    pub display_name: String,
    pub server_url: String,
    pub device_id: String,
}

/// Result of asking the core to restore a saved session at startup.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapResponse {
    /// True when a server address is known (signed in or saved).
    pub configured: bool,
    pub authenticated: bool,
    pub session: Option<SessionInfo>,
    /// Rooms from the local cache, so the list shows before the network.
    pub rooms: Vec<RoomSummary>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RoomVisibility {
    Public,
    Private,
}

impl RoomVisibility {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Private => "private",
        }
    }

    pub(crate) fn parse(value: &str) -> Self {
        match value {
            "public" => Self::Public,
            _ => Self::Private,
        }
    }
}

/// A joined room. Grouped in the UI by `is_space`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoomSummary {
    pub id: String,
    pub name: String,
    pub topic: Option<String>,
    pub visibility: RoomVisibility,
    /// Invite/join code used with `join_room`. Present for private rooms.
    pub join_code: Option<String>,
    pub is_space: bool,
    pub is_direct: bool,
    pub unread: u64,
    pub members: u64,
    pub last_message: Option<String>,
    pub last_activity_ts: Option<u64>,
    pub created_at_ms: u64,
}

/// A joined member of a room, also used for typing indicators.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MemberSummary {
    pub user_id: String,
    pub display_name: String,
    pub is_own: bool,
    pub is_online: bool,
}

/// Body for `create_room`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoomRequest {
    pub name: String,
    pub topic: Option<String>,
    pub visibility: RoomVisibility,
    /// Optional code the user picked. The server may return its own.
    pub invite_code: Option<String>,
    /// Create the room as a space (a container for other rooms).
    #[serde(default)]
    pub is_space: bool,
    #[serde(default)]
    pub is_direct: bool,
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
    pub url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReplyPreview {
    pub message_id: String,
    pub sender_name: String,
    pub body: String,
    #[serde(default)]
    pub attachment_kind: Option<AttachmentKind>,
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
/// `id` is stable for the UI. Before the server acknowledges the message it is
/// `local:<client_msg_id>`; when the server answers, the same row is reconciled
/// in place by `client_msg_id` and the id becomes the server id.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub client_msg_id: String,
    pub server_id: Option<String>,
    pub room_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub body: String,
    pub is_own: bool,
    pub is_edited: bool,
    pub is_deleted: bool,
    pub timestamp_ms: u64,
    pub send_state: SendState,
    pub reply_to: Option<ReplyPreview>,
    pub attachment: Option<Attachment>,
}

/// Snapshot returned when a room is opened.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomView {
    pub room_id: String,
    pub messages: Vec<Message>,
    pub members: Vec<MemberSummary>,
    pub call: Option<CallState>,
    /// False when the room has history older than the cached window.
    pub has_more: bool,
}

/// Socket state shown in the app header.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SyncPhase {
    Offline,
    Connecting,
    Connected,
    Error,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CallDirection {
    Incoming,
    Outgoing,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CallPhase {
    Ringing,
    Connecting,
    Active,
    Ended,
}

/// The complete call model kept by the core.
///
/// The signaling frames are ready for WebRTC: an iOS client only needs to hand
/// them to an `RTCPeerConnection` and to CallKit for the system call UI.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CallState {
    pub call_id: String,
    pub room_id: String,
    pub room_name: String,
    pub peer_id: String,
    pub peer_name: String,
    pub direction: CallDirection,
    pub phase: CallPhase,
    pub is_video: bool,
    pub is_muted: bool,
    pub started_at_ms: u64,
}

/// Actions the UI can apply to the active call.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CallAction {
    Accept,
    Decline,
    Hangup,
    Mute,
    Unmute,
    EnableVideo,
    DisableVideo,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CallSignalKind {
    Invite,
    Accept,
    Reject,
    Hangup,
    Offer,
    Answer,
    IceCandidate,
    Renegotiate,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CallSignal {
    pub call_id: String,
    pub room_id: String,
    pub kind: CallSignalKind,
    #[serde(default)]
    pub payload: Option<String>,
}

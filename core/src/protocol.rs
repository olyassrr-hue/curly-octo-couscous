use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{
    error::CoreError,
    model::{
        CallSignal, CallState, MemberSummary, Message, RoomSummary, RoomVisibility, SendState,
    },
};

/// REST + WebSocket client for the Relay server protocol (version 1).
///
/// REST paths live under `/v1`. Responses may be the bare payload or wrapped in
/// `{ "data": ... }`; both are accepted.
#[derive(Clone)]
pub(crate) struct WireClient {
    http: Client,
    base: String,
    token: String,
}

#[derive(Deserialize)]
struct ApiEnvelope<T> {
    data: T,
}

#[derive(Deserialize)]
struct ApiError {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireProfile {
    #[serde(default, alias = "user_id")]
    pub user_id: Option<String>,
    #[serde(default, alias = "display_name")]
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireRoom {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub visibility: Option<String>,
    #[serde(default)]
    pub join_code: Option<String>,
    #[serde(default)]
    pub members: Option<u64>,
    #[serde(default)]
    pub unread: Option<u64>,
    #[serde(default)]
    pub last_message: Option<String>,
    #[serde(default)]
    pub last_activity: Option<u64>,
    #[serde(default)]
    pub created_at: Option<u64>,
    #[serde(default)]
    pub is_space: bool,
    #[serde(default)]
    pub is_direct: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireMember {
    pub user_id: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub online: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WireMessage {
    pub id: String,
    #[serde(default)]
    pub client_msg_id: Option<String>,
    #[serde(default)]
    pub room_id: Option<String>,
    pub sender_id: String,
    #[serde(default)]
    pub sender_name: Option<String>,
    #[serde(default)]
    pub body: String,
    #[serde(default, alias = "timestampMs")]
    pub timestamp: Option<u64>,
    #[serde(default)]
    pub edited: bool,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateRoomBody<'a> {
    name: &'a str,
    topic: Option<&'a str>,
    visibility: &'a str,
    invite_code: Option<&'a str>,
    is_space: bool,
    is_direct: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JoinRoomBody<'a> {
    code: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OutgoingMessageBody<'a> {
    client_msg_id: &'a str,
    body: &'a str,
    reply_to: Option<&'a str>,
    timestamp: u64,
}

#[derive(Serialize)]
struct TypingBody {
    typing: bool,
}

/// Frames the server can push on the WebSocket.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ServerFrame {
    Ready {
        #[serde(default)]
        rooms: Vec<WireRoom>,
    },
    MessageNew {
        message: WireMessage,
    },
    MessageAck {
        #[serde(default, alias = "clientMsgId")]
        client_msg_id: Option<String>,
        message: WireMessage,
    },
    RoomUpdated {
        room: WireRoom,
    },
    Typing {
        room_id: String,
        user_id: String,
        #[serde(default)]
        display_name: Option<String>,
        typing: bool,
    },
    CallSignal {
        signal: CallSignal,
    },
    CallState {
        state: CallState,
    },
    Error {
        #[serde(default)]
        message: Option<String>,
    },
    Pong,
}

/// Frames the core pushes on the WebSocket.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum ClientFrame<'a> {
    CallSignal { signal: &'a CallSignal },
}

impl WireClient {
    pub(crate) fn new(server_url: &str, token: &str) -> Result<Self, CoreError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(20))
            .user_agent("Relay-iOS/1.0")
            .build()
            .map_err(CoreError::network)?;
        Ok(Self {
            http,
            base: server_url.trim_end_matches('/').to_owned(),
            token: token.to_owned(),
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}/v1{}", self.base, path)
    }

    pub(crate) fn stream_url(&self) -> String {
        let base = if let Some(rest) = self.base.strip_prefix("https://") {
            format!("wss://{rest}")
        } else if let Some(rest) = self.base.strip_prefix("http://") {
            format!("ws://{rest}")
        } else {
            self.base.clone()
        };
        format!("{base}/v1/stream?token={}", percent_encode(&self.token))
    }

    async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, CoreError> {
        let response = self
            .http
            .get(self.url(path))
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(CoreError::network)?;
        decode(response).await
    }

    async fn post<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, CoreError> {
        let response = self
            .http
            .post(self.url(path))
            .bearer_auth(&self.token)
            .json(body)
            .send()
            .await
            .map_err(CoreError::network)?;
        decode(response).await
    }

    pub(crate) async fn profile(&self) -> Result<WireProfile, CoreError> {
        self.get("/me").await
    }

    pub(crate) async fn list_rooms(&self) -> Result<Vec<WireRoom>, CoreError> {
        self.get("/rooms").await
    }

    pub(crate) async fn create_room(
        &self,
        name: &str,
        topic: Option<&str>,
        visibility: RoomVisibility,
        invite_code: Option<&str>,
        is_space: bool,
        is_direct: bool,
    ) -> Result<WireRoom, CoreError> {
        let body = CreateRoomBody {
            name,
            topic,
            visibility: visibility.as_str(),
            invite_code,
            is_space,
            is_direct,
        };
        self.post("/rooms", &body).await
    }

    pub(crate) async fn join_room(&self, code: &str) -> Result<WireRoom, CoreError> {
        self.post("/rooms/join", &JoinRoomBody { code }).await
    }

    pub(crate) async fn history(
        &self,
        room_id: &str,
        before_ms: Option<u64>,
        limit: u32,
    ) -> Result<Vec<WireMessage>, CoreError> {
        let mut path = format!(
            "/rooms/{}/messages?limit={}",
            encode_segment(room_id),
            limit.min(200)
        );
        if let Some(before) = before_ms {
            path.push_str(&format!("&before={before}"));
        }
        self.get(&path).await
    }

    pub(crate) async fn members(&self, room_id: &str) -> Result<Vec<WireMember>, CoreError> {
        self.get(&format!("/rooms/{}/members", encode_segment(room_id)))
            .await
    }

    pub(crate) async fn send_message(
        &self,
        room_id: &str,
        client_msg_id: &str,
        body: &str,
        reply_to: Option<&str>,
        timestamp: u64,
    ) -> Result<WireMessage, CoreError> {
        let body = OutgoingMessageBody {
            client_msg_id,
            body,
            reply_to,
            timestamp,
        };
        self.post(
            &format!("/rooms/{}/messages", encode_segment(room_id)),
            &body,
        )
        .await
    }

    pub(crate) async fn send_typing(&self, room_id: &str, typing: bool) -> Result<(), CoreError> {
        let response = self
            .http
            .post(self.url(&format!("/rooms/{}/typing", encode_segment(room_id))))
            .bearer_auth(&self.token)
            .json(&TypingBody { typing })
            .send()
            .await
            .map_err(CoreError::network)?;
        if response.status().is_success() {
            Ok(())
        } else {
            Err(CoreError::server(server_message(response).await))
        }
    }
}

async fn decode<T: DeserializeOwned>(response: Response) -> Result<T, CoreError> {
    let status = response.status();
    let text = response.text().await.map_err(CoreError::network)?;
    if !status.is_success() {
        return Err(CoreError::server(describe_error(status, &text)));
    }
    if let Ok(value) = serde_json::from_str::<T>(&text) {
        return Ok(value);
    }
    let envelope: ApiEnvelope<T> = serde_json::from_str(&text)?;
    Ok(envelope.data)
}

async fn server_message(response: Response) -> String {
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    describe_error(status, &text)
}

fn describe_error(status: StatusCode, text: &str) -> String {
    if let Ok(error) = serde_json::from_str::<ApiError>(text) {
        if let Some(message) = error.error.or(error.message) {
            if !message.trim().is_empty() {
                return message;
            }
        }
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        format!("The server answered {}", status.as_u16())
    } else {
        let short: String = trimmed.chars().take(280).collect();
        format!("{} ({})", short, status.as_u16())
    }
}

/// Minimal percent-encoding for query values and path segments.
fn percent_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn encode_segment(value: &str) -> String {
    percent_encode(value)
}

impl WireRoom {
    pub(crate) fn to_summary(self) -> RoomSummary {
        RoomSummary {
            is_space: self.is_space,
            visibility: RoomVisibility::parse(self.visibility.as_deref().unwrap_or("private")),
            last_activity_ts: self.last_activity.or(self.created_at),
            created_at_ms: self.created_at.unwrap_or(0),
            unread: self.unread.unwrap_or(0),
            members: self.members.unwrap_or(0),
            is_direct: self.is_direct,
            id: self.id,
            name: self.name,
            topic: self.topic,
            join_code: self.join_code,
            last_message: self.last_message,
        }
    }
}

impl WireMessage {
    pub(crate) fn to_message(self, room_id: &str, own_user_id: &str) -> Message {
        let is_own = self.sender_id == own_user_id;
        Message {
            id: self.id.clone(),
            client_msg_id: self
                .client_msg_id
                .clone()
                .unwrap_or_else(|| self.id.clone()),
            server_id: Some(self.id),
            room_id: self.room_id.unwrap_or_else(|| room_id.to_owned()),
            sender_id: self.sender_id.clone(),
            sender_name: self
                .sender_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| display_from_id(&self.sender_id)),
            body: self.body,
            is_own,
            is_edited: self.edited,
            is_deleted: self.deleted,
            timestamp_ms: self.timestamp.unwrap_or_else(crate::client::now_ms),
            send_state: SendState::Sent,
            reply_to: None,
            attachment: None,
        }
    }
}

impl WireMember {
    pub(crate) fn to_member(self, own_user_id: &str) -> MemberSummary {
        let is_own = self.user_id == own_user_id;
        MemberSummary {
            display_name: self
                .display_name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| display_from_id(&self.user_id)),
            is_online: self.online,
            is_own,
            user_id: self.user_id,
        }
    }
}

/// Turn `@ada:relay` into `ada` for display fallbacks.
pub(crate) fn display_from_id(user_id: &str) -> String {
    let trimmed = user_id.trim_start_matches('@');
    let local = trimmed.split(':').next().unwrap_or(trimmed);
    if local.is_empty() {
        "Unknown".to_owned()
    } else {
        local.to_owned()
    }
}

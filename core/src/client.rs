use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use futures_util::StreamExt;
use relay_proto as wire;
use reqwest::{Method, StatusCode};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tokio::{
    sync::{broadcast, Mutex},
    task::JoinHandle,
};

use crate::{
    error::CoreError, events::CoreEvent, model::*, MAX_MEDIA_FETCH_BYTES, MAX_UPLOAD_BYTES,
};

const SESSION_FILE: &str = "session.json";
const PAGE_SIZE: usize = 40;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// The server pings every ~20 s; silence for longer means the link is dead.
const STREAM_SILENCE: Duration = Duration::from_secs(70);

/// Credentials for a password login. The password is never written to disk.
#[derive(Clone, Debug)]
pub struct LoginRequest {
    pub server: String,
    pub username: String,
    pub password: String,
}

/// Details for creating a new account on a Relay server.
#[derive(Clone, Debug)]
pub struct SignUpRequest {
    pub server: String,
    pub username: String,
    pub password: String,
    pub display_name: Option<String>,
    pub invite_code: Option<String>,
}

/// What the login screen needs to know about a server before signing in.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSummary {
    /// Normalised base URL.
    pub server: String,
    pub name: String,
    /// `open`, `invite` or `closed`.
    pub registration: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedSession {
    server: String,
    token: String,
    user_id: String,
    display_name: Option<String>,
    device_id: String,
}

#[derive(Default)]
struct Timeline {
    /// Confirmed messages, ordered by server sequence number.
    messages: Vec<wire::WireMessage>,
    /// Local echoes that the server has not confirmed yet.
    pending: Vec<Message>,
    has_more: bool,
}

impl Timeline {
    fn upsert(&mut self, message: wire::WireMessage) {
        self.pending.retain(|p| {
            message.client_txn.as_deref().map(|t| format!("local:{t}")) != Some(p.id.clone())
        });
        match self.messages.binary_search_by_key(&message.seq, |m| m.seq) {
            Ok(index) => self.messages[index] = message,
            Err(index) => self.messages.insert(index, message),
        }
    }

    fn view(&self, me: &str) -> Vec<Message> {
        let mut out: Vec<Message> = self.messages.iter().map(|m| to_message(m, me)).collect();
        out.extend(self.pending.iter().cloned());
        out
    }
}

struct Active {
    saved: SavedSession,
    rooms: Vec<RoomSummary>,
    timelines: HashMap<String, Timeline>,
    task: Option<JoinHandle<()>>,
}

struct Inner {
    data_dir: PathBuf,
    http: reqwest::Client,
    events: broadcast::Sender<CoreEvent>,
    active: Mutex<Option<Active>>,
    txn: AtomicU64,
}

/// The client engine used by every Relay shell.
///
/// `RelayCore` is cheap to clone and safe to share across tasks. All UI
/// updates arrive through [`RelayCore::subscribe`] as typed [`CoreEvent`]s.
#[derive(Clone)]
pub struct RelayCore {
    inner: Arc<Inner>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn to_kind(kind: wire::AttachmentKind) -> AttachmentKind {
    match kind {
        wire::AttachmentKind::Image => AttachmentKind::Image,
        wire::AttachmentKind::Video => AttachmentKind::Video,
        wire::AttachmentKind::Audio => AttachmentKind::Audio,
        wire::AttachmentKind::File => AttachmentKind::File,
    }
}

fn to_message(m: &wire::WireMessage, me: &str) -> Message {
    Message {
        id: m.id.clone(),
        event_id: Some(m.id.clone()),
        sender_id: m.sender_id.clone(),
        sender_name: m.sender_name.clone(),
        body: m.body.clone(),
        is_emote: m.is_emote,
        is_edited: m.is_edited,
        is_own: m.sender_id == me,
        timestamp_ms: m.timestamp_ms,
        reply_to: m.reply_to.as_ref().map(|r| ReplyPreview {
            event_id: r.event_id.clone(),
            sender_name: r.sender_name.clone(),
            body: r.body.clone(),
            attachment_kind: r.attachment_kind.map(to_kind),
        }),
        attachment: m.attachment.as_ref().map(|a| Attachment {
            kind: to_kind(a.kind),
            filename: a.filename.clone(),
            mime: a.mime.clone(),
            size: a.size,
            width: None,
            height: None,
        }),
        send_state: SendState::Sent,
        is_redacted: m.is_redacted,
        is_undecryptable: false,
    }
}

fn to_room(r: wire::RoomSummary) -> RoomSummary {
    RoomSummary {
        id: r.id,
        name: r.name,
        topic: r.topic,
        avatar_url: r.avatar_url,
        is_space: r.is_space,
        is_direct: r.is_direct,
        is_encrypted: r.is_encrypted,
        unread: r.unread,
        mentions: r.mentions,
        members: r.members,
        last_message: r.last_message,
        last_activity_ts: r.last_activity_ts,
        parent_space_ids: r.parent_space_ids,
    }
}

/// Accepts `chat.example.com`, `https://chat.example.com/` or
/// `http://192.168.1.5:8080` and returns a clean base URL. A bare host
/// defaults to HTTPS.
pub(crate) fn normalize_server(input: &str) -> Result<String, CoreError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Enter your server address.".to_owned(),
        ));
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let mut url = reqwest::Url::parse(&with_scheme).map_err(|_| {
        CoreError::InvalidInput("That server address does not look right.".to_owned())
    })?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(CoreError::InvalidInput(
            "The server address must start with http:// or https://.".to_owned(),
        ));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

/// Builds the HTTP client. On Android the operating system's certificate
/// store is only reachable through Java, which a Tauri app does not set up for
/// Rust, so trusted roots are bundled instead (they cover Let's Encrypt and
/// every other public CA). Enable the `bundled-roots` feature to do the same
/// on other platforms.
fn build_http_client() -> Result<reqwest::Client, CoreError> {
    let builder = reqwest::Client::builder()
        .user_agent(concat!("Relay/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(10));
    #[cfg(any(target_os = "android", feature = "bundled-roots"))]
    let builder = builder.tls_certs_only(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|der| reqwest::Certificate::from_der(der.as_ref()).ok()),
    );
    builder.build().map_err(CoreError::other)
}

fn api_url(server: &str, path: &str) -> String {
    format!("{server}{}{path}", wire::API_PREFIX)
}

impl RelayCore {
    /// Create the core. `data_dir` is supplied by the host (for example the
    /// Tauri app-data directory); the core never guesses OS-specific paths.
    pub fn new(data_dir: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir)?;
        let http = build_http_client()?;
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            inner: Arc::new(Inner {
                data_dir,
                http,
                events,
                active: Mutex::new(None),
                txn: AtomicU64::new(1),
            }),
        })
    }

    /// Subscribe to room, timeline, typing and sync updates.
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.inner.events.subscribe()
    }

    fn emit(&self, event: CoreEvent) {
        // No subscribers is fine (for example before the UI has loaded).
        let _ = self.inner.events.send(event);
    }

    fn session_path(&self) -> PathBuf {
        self.inner.data_dir.join(SESSION_FILE)
    }

    // ------------------------------------------------------------ session

    fn read_saved(&self) -> Option<SavedSession> {
        let text = std::fs::read_to_string(self.session_path()).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn write_saved(&self, saved: &SavedSession) -> Result<(), CoreError> {
        let path = self.session_path();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(saved)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn info_of(saved: &SavedSession) -> SessionInfo {
        SessionInfo {
            user_id: saved.user_id.clone(),
            display_name: saved.display_name.clone(),
            server: saved.server.clone(),
            device_id: saved.device_id.clone(),
        }
    }

    /// Restore the saved session, if one exists. This does not need the
    /// network: the background stream reports a revoked token afterwards.
    pub async fn bootstrap(&self) -> BootstrapResponse {
        if self.inner.active.lock().await.is_some() {
            let guard = self.inner.active.lock().await;
            let session = guard.as_ref().map(|a| Self::info_of(&a.saved));
            return BootstrapResponse {
                authenticated: session.is_some(),
                session,
            };
        }
        match self.read_saved() {
            Some(saved) => {
                let info = Self::info_of(&saved);
                self.start_session(saved).await;
                BootstrapResponse {
                    authenticated: true,
                    session: Some(info),
                }
            }
            None => BootstrapResponse {
                authenticated: false,
                session: None,
            },
        }
    }

    async fn start_session(&self, saved: SavedSession) {
        let info = Self::info_of(&saved);
        // The session must exist before the stream task starts: the task reads
        // its credentials from it and would otherwise find nothing and quit.
        *self.inner.active.lock().await = Some(Active {
            saved,
            rooms: Vec::new(),
            timelines: HashMap::new(),
            task: None,
        });
        let core = self.clone();
        let task = tokio::spawn(async move { core.stream_loop().await });
        if let Some(active) = self.inner.active.lock().await.as_mut() {
            active.task = Some(task);
        }
        self.emit(CoreEvent::SessionChanged {
            session: Some(info),
        });
        self.emit(CoreEvent::SyncState {
            state: SyncPhase::Connecting,
            detail: None,
        });
    }

    async fn clear_session(&self) {
        let active = self.inner.active.lock().await.take();
        if let Some(mut active) = active {
            if let Some(task) = active.task.take() {
                task.abort();
            }
        }
        let _ = std::fs::remove_file(self.session_path());
        self.emit(CoreEvent::SessionChanged { session: None });
    }

    /// The server rejected our token: forget the session so the UI shows login.
    async fn session_ended(&self) {
        self.clear_session().await;
        self.emit(CoreEvent::Error {
            message: "You were signed out. Sign in again.".to_owned(),
        });
    }

    /// Look at a server before signing in: validates the address and reports
    /// whether accounts can be created.
    pub async fn server_summary(&self, server: &str) -> Result<ServerSummary, CoreError> {
        let server = normalize_server(server)?;
        let response = self
            .inner
            .http
            .get(api_url(&server, "/info"))
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(|e| CoreError::Network(e.without_url().to_string()))?;
        let status = response.status();
        let info: wire::ServerInfo = response.json().await.map_err(|_| {
            CoreError::Server("That address does not look like a Relay server.".to_owned())
        })?;
        if !status.is_success() {
            return Err(CoreError::Server(
                "That address does not look like a Relay server.".to_owned(),
            ));
        }
        Ok(ServerSummary {
            server,
            name: info.name,
            registration: info.registration,
        })
    }

    async fn finish_auth(
        &self,
        server: String,
        auth: wire::AuthResponse,
    ) -> Result<SessionInfo, CoreError> {
        let saved = SavedSession {
            server,
            token: auth.token,
            user_id: auth.user.user_id,
            display_name: auth.user.display_name,
            device_id: auth.device_id,
        };
        self.write_saved(&saved)?;
        let info = Self::info_of(&saved);
        self.start_session(saved).await;
        Ok(info)
    }

    async fn public_post<T: DeserializeOwned>(
        &self,
        server: &str,
        path: &str,
        body: serde_json::Value,
    ) -> Result<T, CoreError> {
        let response = self
            .inner
            .http
            .post(api_url(server, path))
            .json(&body)
            .timeout(REQUEST_TIMEOUT)
            .send()
            .await
            .map_err(|e| CoreError::Network(e.without_url().to_string()))?;
        Self::decode(response).await
    }

    /// Sign in with a username and password, save the session and start the
    /// live stream.
    pub async fn login(&self, request: LoginRequest) -> Result<SessionInfo, CoreError> {
        if self.inner.active.lock().await.is_some() {
            return Err(CoreError::AlreadyAuthenticated);
        }
        let server = normalize_server(&request.server)?;
        let auth: wire::AuthResponse = self
            .public_post(
                &server,
                "/login",
                serde_json::to_value(wire::LoginRequest {
                    username: request.username.trim().to_owned(),
                    password: request.password,
                    device_name: Some(device_name()),
                })?,
            )
            .await?;
        self.finish_auth(server, auth).await
    }

    /// Create an account and sign in with it.
    pub async fn sign_up(&self, request: SignUpRequest) -> Result<SessionInfo, CoreError> {
        if self.inner.active.lock().await.is_some() {
            return Err(CoreError::AlreadyAuthenticated);
        }
        let server = normalize_server(&request.server)?;
        let auth: wire::AuthResponse = self
            .public_post(
                &server,
                "/register",
                serde_json::to_value(wire::RegisterRequest {
                    username: request.username.trim().to_owned(),
                    password: request.password,
                    display_name: request.display_name.filter(|d| !d.trim().is_empty()),
                    invite_code: request.invite_code.filter(|c| !c.trim().is_empty()),
                    device_name: Some(device_name()),
                })?,
            )
            .await?;
        self.finish_auth(server, auth).await
    }

    /// Sign out on the server (best effort), stop background work and remove
    /// the saved session.
    pub async fn logout(&self) -> Result<(), CoreError> {
        let creds = self.creds().await.ok();
        if let Some((server, token)) = creds {
            let _ = self
                .inner
                .http
                .post(api_url(&server, "/logout"))
                .bearer_auth(token)
                .timeout(Duration::from_secs(5))
                .send()
                .await;
        }
        self.clear_session().await;
        Ok(())
    }

    // --------------------------------------------------------------- http

    async fn creds(&self) -> Result<(String, String), CoreError> {
        let guard = self.inner.active.lock().await;
        let active = guard.as_ref().ok_or(CoreError::NotAuthenticated)?;
        Ok((active.saved.server.clone(), active.saved.token.clone()))
    }

    async fn me(&self) -> Result<String, CoreError> {
        let guard = self.inner.active.lock().await;
        Ok(guard
            .as_ref()
            .ok_or(CoreError::NotAuthenticated)?
            .saved
            .user_id
            .clone())
    }

    async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, CoreError> {
        let response = Self::check(response).await?;
        response
            .json::<T>()
            .await
            .map_err(|e| CoreError::Server(format!("The server sent an unexpected reply ({e}).")))
    }

    async fn check(response: reqwest::Response) -> Result<reqwest::Response, CoreError> {
        if response.status().is_success() {
            return Ok(response);
        }
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        let message = serde_json::from_str::<wire::ErrorBody>(&text)
            .map(|b| b.error)
            .unwrap_or_else(|_| format!("The server answered with an error ({status})."));
        Err(CoreError::Server(message))
    }

    /// Authenticated request. A 401 means the session is gone.
    async fn send(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<reqwest::Response, CoreError> {
        let (server, token) = self.creds().await?;
        let mut request = self
            .inner
            .http
            .request(method, api_url(&server, path))
            .bearer_auth(token)
            .timeout(REQUEST_TIMEOUT);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request
            .send()
            .await
            .map_err(|e| CoreError::Network(e.without_url().to_string()))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            self.session_ended().await;
            return Err(CoreError::NotAuthenticated);
        }
        Ok(response)
    }

    async fn call<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<T, CoreError> {
        Self::decode(self.send(method, path, body).await?).await
    }

    async fn call_unit(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<(), CoreError> {
        Self::check(self.send(method, path, body).await?)
            .await
            .map(|_| ())
    }

    // -------------------------------------------------------------- rooms

    async fn refresh_rooms(&self) -> Result<(), CoreError> {
        let rooms: Vec<wire::RoomSummary> = self.call(Method::GET, "/rooms", None).await?;
        let rooms: Vec<RoomSummary> = rooms.into_iter().map(to_room).collect();
        {
            let mut guard = self.inner.active.lock().await;
            if let Some(active) = guard.as_mut() {
                active.rooms = rooms.clone();
            }
        }
        self.emit(CoreEvent::RoomsUpdated { rooms });
        Ok(())
    }

    async fn fetch_members(&self, room_id: &str) -> Result<Vec<MemberSummary>, CoreError> {
        let me = self.me().await?;
        let members: Vec<wire::Member> = self
            .call(Method::GET, &format!("/rooms/{room_id}/members"), None)
            .await
            .map_err(|e| not_found_as_room(e, room_id))?;
        Ok(members
            .into_iter()
            .map(|m| MemberSummary {
                is_own: m.user_id == me,
                user_id: m.user_id,
                display_name: m.display_name,
                avatar_url: m.avatar_url,
            })
            .collect())
    }

    async fn fetch_page(
        &self,
        room_id: &str,
        before: Option<i64>,
    ) -> Result<wire::MessagesPage, CoreError> {
        let mut path = format!("/rooms/{room_id}/messages?limit={PAGE_SIZE}");
        if let Some(before) = before {
            path.push_str(&format!("&before={before}"));
        }
        self.call(Method::GET, &path, None)
            .await
            .map_err(|e| not_found_as_room(e, room_id))
    }

    fn emit_timeline(&self, room_id: &str, messages: Vec<Message>) {
        self.emit(CoreEvent::TimelineUpdated {
            room_id: room_id.to_owned(),
            messages,
        });
    }

    /// Open a room and return its current timeline and member list.
    pub async fn open_room(&self, room_id: &str) -> Result<RoomView, CoreError> {
        let me = self.me().await?;
        let cached = {
            let guard = self.inner.active.lock().await;
            guard
                .as_ref()
                .and_then(|a| a.timelines.get(room_id))
                .map(|t| t.view(&me))
        };
        let messages = match cached {
            Some(messages) => messages,
            None => {
                let page = self.fetch_page(room_id, None).await?;
                let mut guard = self.inner.active.lock().await;
                let active = guard.as_mut().ok_or(CoreError::NotAuthenticated)?;
                let timeline = active.timelines.entry(room_id.to_owned()).or_default();
                for message in page.messages {
                    timeline.upsert(message);
                }
                timeline.has_more = page.has_more;
                timeline.view(&me)
            }
        };
        let members = self.fetch_members(room_id).await?;
        Ok(RoomView {
            room_id: room_id.to_owned(),
            messages,
            members,
        })
    }

    /// Fetch older messages. Returns `true` when the start of the room
    /// history has been reached.
    pub async fn load_older(&self, room_id: &str) -> Result<bool, CoreError> {
        let me = self.me().await?;
        let oldest = {
            let guard = self.inner.active.lock().await;
            let timeline = guard.as_ref().and_then(|a| a.timelines.get(room_id));
            match timeline {
                Some(t) if !t.has_more => return Ok(true),
                Some(t) => t.messages.first().map(|m| m.seq),
                None => None,
            }
        };
        let page = self.fetch_page(room_id, oldest).await?;
        let (view, reached) = {
            let mut guard = self.inner.active.lock().await;
            let active = guard.as_mut().ok_or(CoreError::NotAuthenticated)?;
            let timeline = active.timelines.entry(room_id.to_owned()).or_default();
            for message in page.messages {
                timeline.upsert(message);
            }
            timeline.has_more = page.has_more;
            (timeline.view(&me), !page.has_more)
        };
        self.emit_timeline(room_id, view);
        Ok(reached)
    }

    /// After a reconnect: pull the newest page of every opened room so nothing
    /// sent while offline is missed.
    async fn resync_open_rooms(&self) {
        let rooms: Vec<String> = {
            let guard = self.inner.active.lock().await;
            guard
                .as_ref()
                .map(|a| a.timelines.keys().cloned().collect())
                .unwrap_or_default()
        };
        let Ok(me) = self.me().await else { return };
        for room_id in rooms {
            let Ok(page) = self.fetch_page(&room_id, None).await else {
                continue;
            };
            let view = {
                let mut guard = self.inner.active.lock().await;
                let Some(active) = guard.as_mut() else { return };
                let Some(timeline) = active.timelines.get_mut(&room_id) else {
                    continue;
                };
                // A gap (we missed more than one page) is repaired by starting over.
                let newest_known = timeline.messages.last().map(|m| m.seq).unwrap_or(0);
                let page_oldest = page.messages.first().map(|m| m.seq).unwrap_or(i64::MAX);
                if page.has_more && page_oldest > newest_known + 1 && !timeline.messages.is_empty()
                {
                    timeline.messages.clear();
                    timeline.has_more = true;
                }
                for message in page.messages {
                    timeline.upsert(message);
                }
                if timeline.messages.len() <= PAGE_SIZE {
                    timeline.has_more = page.has_more;
                }
                timeline.view(&me)
            };
            self.emit_timeline(&room_id, view);
        }
    }

    // ------------------------------------------------------------ actions

    fn next_txn(&self) -> String {
        format!(
            "{}-{}",
            now_ms(),
            self.inner.txn.fetch_add(1, Ordering::Relaxed)
        )
    }

    /// Send markdown text; `reply_to` is a message id.
    pub async fn send_message(
        &self,
        room_id: &str,
        body: &str,
        reply_to: Option<&str>,
    ) -> Result<(), CoreError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(CoreError::InvalidInput(
                "Write something before sending.".to_owned(),
            ));
        }
        let me = self.me().await?;
        let txn = self.next_txn();
        let (sender_name, reply_preview) = {
            let guard = self.inner.active.lock().await;
            let active = guard.as_ref().ok_or(CoreError::NotAuthenticated)?;
            let reply = reply_to.and_then(|id| {
                active
                    .timelines
                    .get(room_id)
                    .and_then(|t| t.messages.iter().find(|m| m.id == id))
                    .map(|m| ReplyPreview {
                        event_id: m.id.clone(),
                        sender_name: m.sender_name.clone(),
                        body: m.body.chars().take(140).collect(),
                        attachment_kind: m.attachment.as_ref().map(|a| to_kind(a.kind)),
                    })
            });
            (
                active
                    .saved
                    .display_name
                    .clone()
                    .unwrap_or_else(|| active.saved.user_id.clone()),
                reply,
            )
        };
        let local = Message {
            id: format!("local:{txn}"),
            event_id: None,
            sender_id: me.clone(),
            sender_name,
            body: body.to_owned(),
            is_emote: false,
            is_edited: false,
            is_own: true,
            timestamp_ms: now_ms(),
            reply_to: reply_preview,
            attachment: None,
            send_state: SendState::Sending,
            is_redacted: false,
            is_undecryptable: false,
        };
        self.add_pending(room_id, local, &me).await;

        let result: Result<wire::WireMessage, CoreError> = self
            .call(
                Method::POST,
                &format!("/rooms/{room_id}/messages"),
                Some(serde_json::to_value(wire::SendMessageRequest {
                    body: body.to_owned(),
                    reply_to: reply_to.map(str::to_owned),
                    client_txn: Some(txn.clone()),
                    is_emote: false,
                })?),
            )
            .await;
        match result {
            Ok(message) => {
                self.apply_message(room_id, message, &me).await;
                Ok(())
            }
            Err(error) => {
                self.mark_pending_failed(room_id, &txn, &me).await;
                Err(error)
            }
        }
    }

    async fn add_pending(&self, room_id: &str, local: Message, me: &str) {
        let view = {
            let mut guard = self.inner.active.lock().await;
            let Some(active) = guard.as_mut() else { return };
            let Some(timeline) = active.timelines.get_mut(room_id) else {
                return;
            };
            timeline.pending.push(local);
            timeline.view(me)
        };
        self.emit_timeline(room_id, view);
    }

    async fn mark_pending_failed(&self, room_id: &str, txn: &str, me: &str) {
        let view = {
            let mut guard = self.inner.active.lock().await;
            let Some(active) = guard.as_mut() else { return };
            let Some(timeline) = active.timelines.get_mut(room_id) else {
                return;
            };
            let id = format!("local:{txn}");
            for pending in timeline.pending.iter_mut().filter(|p| p.id == id) {
                pending.send_state = SendState::Failed;
            }
            timeline.view(me)
        };
        self.emit_timeline(room_id, view);
    }

    /// Insert or replace a confirmed message and tell the UI.
    async fn apply_message(&self, room_id: &str, message: wire::WireMessage, me: &str) {
        let view = {
            let mut guard = self.inner.active.lock().await;
            let Some(active) = guard.as_mut() else { return };
            // Rooms nobody has opened yet are loaded fresh when they are.
            let Some(timeline) = active.timelines.get_mut(room_id) else {
                return;
            };
            timeline.upsert(message);
            timeline.view(me)
        };
        self.emit_timeline(room_id, view);
    }

    /// Edit one of your own messages.
    pub async fn edit_message(
        &self,
        room_id: &str,
        event_id: &str,
        body: &str,
    ) -> Result<(), CoreError> {
        let me = self.me().await?;
        let updated: wire::WireMessage = self
            .call(
                Method::PATCH,
                &format!("/rooms/{room_id}/messages/{event_id}"),
                Some(serde_json::to_value(wire::EditMessageRequest {
                    body: body.trim().to_owned(),
                })?),
            )
            .await?;
        self.apply_message(room_id, updated, &me).await;
        Ok(())
    }

    /// Delete one of your own messages (it stays visible as "deleted").
    pub async fn delete_message(&self, room_id: &str, event_id: &str) -> Result<(), CoreError> {
        self.call_unit(
            Method::DELETE,
            &format!("/rooms/{room_id}/messages/{event_id}"),
            None,
        )
        .await
    }

    /// Send a typing notice. Failures are not interesting to the user.
    pub async fn send_typing(&self, room_id: &str, typing: bool) -> Result<(), CoreError> {
        self.call_unit(
            Method::POST,
            &format!("/rooms/{room_id}/typing"),
            Some(serde_json::to_value(wire::TypingRequest { typing })?),
        )
        .await
    }

    /// Upload a file as a message.
    pub async fn send_attachment(
        &self,
        room_id: &str,
        filename: &str,
        mime: &str,
        data: Vec<u8>,
    ) -> Result<(), CoreError> {
        if data.is_empty() {
            return Err(CoreError::InvalidInput("That file is empty.".to_owned()));
        }
        if data.len() > MAX_UPLOAD_BYTES {
            return Err(CoreError::InvalidInput(
                "The file is too large. Relay uploads files up to 25 MB.".to_owned(),
            ));
        }
        let me = self.me().await?;
        let (server, token) = self.creds().await?;
        let mut url =
            reqwest::Url::parse(&api_url(&server, &format!("/rooms/{room_id}/attachments")))
                .map_err(CoreError::other)?;
        url.query_pairs_mut()
            .append_pair("filename", filename)
            .append_pair("mime", mime);
        let response = self
            .inner
            .http
            .post(url)
            .bearer_auth(token)
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .body(data)
            .timeout(UPLOAD_TIMEOUT)
            .send()
            .await
            .map_err(|e| CoreError::Network(e.without_url().to_string()))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            self.session_ended().await;
            return Err(CoreError::NotAuthenticated);
        }
        let message: wire::WireMessage = Self::decode(response).await?;
        self.apply_message(room_id, message, &me).await;
        Ok(())
    }

    /// Mark everything in the room as read.
    pub async fn mark_room_read(&self, room_id: &str) -> Result<(), CoreError> {
        self.call_unit(Method::POST, &format!("/rooms/{room_id}/read"), None)
            .await
    }

    /// Download an attachment and return its bytes with the MIME type.
    pub async fn get_media_bytes(
        &self,
        room_id: &str,
        event_id: &str,
    ) -> Result<(Vec<u8>, String), CoreError> {
        let (att_id, mime) = {
            let guard = self.inner.active.lock().await;
            let active = guard.as_ref().ok_or(CoreError::NotAuthenticated)?;
            let attachment = active
                .timelines
                .get(room_id)
                .and_then(|t| t.messages.iter().find(|m| m.id == event_id))
                .and_then(|m| m.attachment.clone())
                .ok_or_else(|| {
                    CoreError::InvalidInput("That message has no attachment.".to_owned())
                })?;
            (attachment.id, attachment.mime)
        };
        if let Some(size) = self.attachment_size(room_id, event_id).await {
            if size as usize > MAX_MEDIA_FETCH_BYTES {
                return Err(CoreError::InvalidInput(
                    "That file is too large to preview.".to_owned(),
                ));
            }
        }
        let response = Self::check(
            self.send(Method::GET, &format!("/media/{att_id}"), None)
                .await?,
        )
        .await?;
        let content_type = mime
            .or_else(|| {
                response
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "application/octet-stream".to_owned());
        let bytes = response
            .bytes()
            .await
            .map_err(|e| CoreError::Network(e.without_url().to_string()))?;
        if bytes.is_empty() {
            return Err(CoreError::Server(
                "The file on the server is empty.".to_owned(),
            ));
        }
        if bytes.len() > MAX_MEDIA_FETCH_BYTES {
            return Err(CoreError::InvalidInput(
                "That file is too large to preview.".to_owned(),
            ));
        }
        Ok((bytes.to_vec(), content_type))
    }

    /// Download an attachment and return it as a `data:` URL.
    pub async fn get_media(&self, room_id: &str, event_id: &str) -> Result<String, CoreError> {
        let (bytes, content_type) = self.get_media_bytes(room_id, event_id).await?;
        Ok(format!(
            "data:{content_type};base64,{}",
            STANDARD.encode(&bytes)
        ))
    }

    async fn attachment_size(&self, room_id: &str, event_id: &str) -> Option<u64> {
        let guard = self.inner.active.lock().await;
        guard
            .as_ref()?
            .timelines
            .get(room_id)?
            .messages
            .iter()
            .find(|m| m.id == event_id)?
            .attachment
            .as_ref()?
            .size
    }

    // ------------------------------------------------- spaces and people

    /// Create a space (it comes with a `general` room). Returns its id.
    pub async fn create_space(&self, name: &str, public: bool) -> Result<String, CoreError> {
        let id: wire::IdResponse = self
            .call(
                Method::POST,
                "/spaces",
                Some(serde_json::to_value(wire::CreateSpaceRequest {
                    name: name.to_owned(),
                    public,
                })?),
            )
            .await?;
        self.refresh_rooms().await?;
        Ok(id.id)
    }

    /// Create a room, optionally inside a space you own. Returns its id.
    pub async fn create_room(
        &self,
        name: &str,
        topic: Option<&str>,
        space_id: Option<&str>,
        public: bool,
    ) -> Result<String, CoreError> {
        let id: wire::IdResponse = self
            .call(
                Method::POST,
                "/rooms",
                Some(serde_json::to_value(wire::CreateRoomRequest {
                    name: name.to_owned(),
                    topic: topic.map(str::to_owned),
                    space_id: space_id.map(str::to_owned),
                    public,
                })?),
            )
            .await?;
        self.refresh_rooms().await?;
        Ok(id.id)
    }

    /// Open (or create) a direct message with someone. Returns the room id.
    pub async fn start_direct(&self, user_id: &str) -> Result<String, CoreError> {
        let id: wire::IdResponse = self
            .call(
                Method::POST,
                "/dm",
                Some(serde_json::to_value(wire::DirectRequest {
                    user_id: user_id.to_owned(),
                })?),
            )
            .await?;
        self.refresh_rooms().await?;
        Ok(id.id)
    }

    /// Public rooms and spaces you have not joined yet.
    pub async fn discover(&self) -> Result<Vec<RoomSummary>, CoreError> {
        let rooms: Vec<wire::RoomSummary> = self.call(Method::GET, "/discover", None).await?;
        Ok(rooms.into_iter().map(to_room).collect())
    }

    pub async fn join_room(&self, room_id: &str) -> Result<(), CoreError> {
        self.call_unit(Method::POST, &format!("/rooms/{room_id}/join"), None)
            .await?;
        self.refresh_rooms().await
    }

    pub async fn leave_room(&self, room_id: &str) -> Result<(), CoreError> {
        self.call_unit(Method::POST, &format!("/rooms/{room_id}/leave"), None)
            .await?;
        {
            let mut guard = self.inner.active.lock().await;
            if let Some(active) = guard.as_mut() {
                active.timelines.remove(room_id);
            }
        }
        self.refresh_rooms().await
    }

    pub async fn invite_user(&self, room_id: &str, user_id: &str) -> Result<(), CoreError> {
        self.call_unit(
            Method::POST,
            &format!("/rooms/{room_id}/members"),
            Some(serde_json::to_value(wire::InviteRequest {
                user_id: user_id.to_owned(),
            })?),
        )
        .await
    }

    // ------------------------------------------------------- live stream

    /// Reconnects forever (with backoff) until the session ends.
    async fn stream_loop(self) {
        let mut backoff = 1u64;
        loop {
            self.emit(CoreEvent::SyncState {
                state: SyncPhase::Connecting,
                detail: None,
            });
            match self.stream_once(&mut backoff).await {
                Ok(StreamEnd::SignedOut) => return,
                Ok(StreamEnd::Closed) => {
                    self.emit(CoreEvent::SyncState {
                        state: SyncPhase::Error,
                        detail: Some(
                            "The connection to the server was closed. Reconnecting…".to_owned(),
                        ),
                    });
                }
                Err(error) => {
                    self.emit(CoreEvent::SyncState {
                        state: SyncPhase::Error,
                        detail: Some(format!("{error} Retrying…")),
                    });
                }
            }
            tokio::time::sleep(Duration::from_secs(backoff)).await;
            backoff = (backoff * 2).min(15);
        }
    }

    async fn stream_once(&self, backoff: &mut u64) -> Result<StreamEnd, CoreError> {
        let (server, token) = match self.creds().await {
            Ok(c) => c,
            Err(_) => return Ok(StreamEnd::SignedOut),
        };
        let response = self
            .inner
            .http
            .get(api_url(&server, "/events"))
            .bearer_auth(token)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .send()
            .await
            .map_err(|e| CoreError::Network(e.without_url().to_string()))?;
        if response.status() == StatusCode::UNAUTHORIZED {
            self.session_ended().await;
            return Ok(StreamEnd::SignedOut);
        }
        let response = Self::check(response).await?;
        let mut stream = response.bytes_stream();
        let mut buffer: Vec<u8> = Vec::new();
        loop {
            let chunk = match tokio::time::timeout(STREAM_SILENCE, stream.next()).await {
                Err(_) => {
                    return Err(CoreError::Network(
                        "the server stopped responding".to_owned(),
                    ))
                }
                Ok(None) => return Ok(StreamEnd::Closed),
                Ok(Some(Err(e))) => return Err(CoreError::Network(e.without_url().to_string())),
                Ok(Some(Ok(chunk))) => chunk,
            };
            buffer.extend_from_slice(&chunk);
            while let Some(end) = find_event_end(&buffer) {
                let block: Vec<u8> = buffer.drain(..end.0 + end.1).collect();
                let text = String::from_utf8_lossy(&block[..end.0]);
                let data: Vec<&str> = text
                    .lines()
                    .filter_map(|l| l.strip_prefix("data:"))
                    .map(|l| l.strip_prefix(' ').unwrap_or(l))
                    .collect();
                if data.is_empty() {
                    continue; // keep-alive comment
                }
                let Ok(event) = serde_json::from_str::<wire::WsEvent>(&data.join("\n")) else {
                    continue;
                };
                if matches!(event, wire::WsEvent::Ready { .. }) {
                    *backoff = 1;
                }
                if let StreamEnd::SignedOut = self.handle_event(event).await {
                    return Ok(StreamEnd::SignedOut);
                }
            }
        }
    }

    async fn handle_event(&self, event: wire::WsEvent) -> StreamEnd {
        let Ok(me) = self.me().await else {
            return StreamEnd::SignedOut;
        };
        match event {
            wire::WsEvent::Ready { .. } => {
                self.emit(CoreEvent::SyncState {
                    state: SyncPhase::Syncing,
                    detail: None,
                });
                if let Err(error) = self.refresh_rooms().await {
                    tracing::warn!("room refresh failed: {error}");
                }
                self.resync_open_rooms().await;
            }
            wire::WsEvent::Message { room_id, message }
            | wire::WsEvent::MessageUpdated { room_id, message } => {
                self.apply_message(&room_id, message, &me).await;
            }
            wire::WsEvent::Typing { room_id, users } => {
                let users = users
                    .into_iter()
                    .filter(|u| u.user_id != me)
                    .map(|u| MemberSummary {
                        user_id: u.user_id,
                        display_name: u.display_name,
                        avatar_url: u.avatar_url,
                        is_own: false,
                    })
                    .collect();
                self.emit(CoreEvent::Typing { room_id, users });
            }
            wire::WsEvent::RoomsChanged => {
                if let Err(error) = self.refresh_rooms().await {
                    tracing::warn!("room refresh failed: {error}");
                }
            }
            wire::WsEvent::SignedOut => {
                self.session_ended().await;
                return StreamEnd::SignedOut;
            }
        }
        StreamEnd::Closed
    }
}

enum StreamEnd {
    SignedOut,
    Closed,
}

/// Finds the end of one SSE event block. Returns (block length, separator length).
fn find_event_end(buffer: &[u8]) -> Option<(usize, usize)> {
    let lf = buffer.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
    let crlf = buffer
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4));
    match (lf, crlf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}

fn not_found_as_room(error: CoreError, room_id: &str) -> CoreError {
    match &error {
        CoreError::Server(message) if message == "Not found." => {
            CoreError::RoomNotFound(room_id.to_owned())
        }
        _ => error,
    }
}

fn device_name() -> String {
    let os = if cfg!(target_os = "ios") {
        "iPhone"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "Mac"
    } else {
        "Linux"
    };
    format!("Relay on {os}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_server_addresses() {
        assert_eq!(
            normalize_server("chat.example.com").unwrap(),
            "https://chat.example.com"
        );
        assert_eq!(
            normalize_server(" https://chat.example.com/ ").unwrap(),
            "https://chat.example.com"
        );
        assert_eq!(
            normalize_server("http://192.168.1.5:8080").unwrap(),
            "http://192.168.1.5:8080"
        );
        assert_eq!(
            normalize_server("example.com/relay/?x=1#y").unwrap(),
            "https://example.com/relay"
        );
        assert!(normalize_server("").is_err());
        assert!(normalize_server("ftp://example.com").is_err());
    }

    #[test]
    fn splits_sse_blocks() {
        let buf = b"data: {\"a\":1}\n\ndata: x";
        assert_eq!(find_event_end(buf), Some((13, 2)));
        assert_eq!(find_event_end(b"data: partial"), None);
        assert_eq!(find_event_end(b": ka\r\n\r\nrest"), Some((4, 4)));
    }
}

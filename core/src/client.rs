use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::{broadcast, mpsc, RwLock};
use tokio_tungstenite::tungstenite::Message as WsMessage;

use crate::{
    error::CoreError,
    events::CoreEvent,
    model::{
        CallState, CreateRoomRequest, MemberSummary, Message, RoomSummary, RoomView, SendState,
        SessionInfo, SyncPhase,
    },
    protocol::{display_from_id, ClientFrame, ServerFrame, WireClient},
    store::Store,
    MAX_MESSAGE_BYTES,
};

const EVENT_CHANNEL_CAPACITY: usize = 512;
const MESSAGE_PAGE: u32 = 120;
const RECONNECT_MIN_SECS: u64 = 1;
const RECONNECT_MAX_SECS: u64 = 20;

/// Connection details for the token-based session store.
///
/// There is no password login: the app collects the server address and an
/// access token (paste it, or get it from your own auth service), then the core
/// keeps the session and reconnects on launch.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInRequest {
    pub server_url: String,
    pub token: String,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct StoredSession {
    session: SessionInfo,
    token: String,
}

/// Shared state behind `Core`. Not public: hosts only see `Core`.
pub(crate) struct Inner {
    pub(crate) data_dir: PathBuf,
    pub(crate) store: Store,
    pub(crate) events: broadcast::Sender<CoreEvent>,
    pub(crate) session: RwLock<Option<SessionInfo>>,
    pub(crate) token: RwLock<Option<String>>,
    pub(crate) call: RwLock<Option<CallState>>,
    pub(crate) outbound: RwLock<Option<mpsc::UnboundedSender<String>>>,
    pub(crate) open_rooms: RwLock<HashSet<String>>,
    pub(crate) shutdown: AtomicBool,
    pub(crate) socket_started: AtomicBool,
}

impl Inner {
    pub(crate) fn emit(&self, event: CoreEvent) {
        // No receivers is fine: the UI may not be attached yet.
        let _ = self.events.send(event);
    }

    pub(crate) fn emit_rooms(&self) {
        if let Ok(rooms) = self.store.rooms() {
            self.emit(CoreEvent::RoomsUpdated { rooms });
        }
    }

    /// Send the cached stream for a room to the UI.
    pub(crate) async fn push_timeline(&self, room_id: &str) {
        match self.store.messages(room_id, MESSAGE_PAGE) {
            Ok(messages) => self.emit(CoreEvent::TimelineUpdated {
                room_id: room_id.to_owned(),
                messages,
            }),
            Err(error) => self.emit(CoreEvent::Error {
                message: error.to_string(),
            }),
        }
    }

    pub(crate) async fn push_timeline_if_open(&self, room_id: &str) {
        if self.open_rooms.read().await.contains(room_id) {
            self.push_timeline(room_id).await;
        }
    }

    pub(crate) async fn own_user_id(&self) -> Option<String> {
        self.session
            .read()
            .await
            .as_ref()
            .map(|s| s.user_id.clone())
    }

    pub(crate) async fn push_call(&self, call: Option<CallState>) {
        *self.call.write().await = call.clone();
        self.emit(CoreEvent::CallUpdated { call });
    }

    pub(crate) async fn send_frame(&self, frame: &ClientFrame<'_>) -> Result<(), CoreError> {
        let text = serde_json::to_string(frame)?;
        let guard = self.outbound.read().await;
        match guard.as_ref() {
            Some(sender) => sender
                .send(text)
                .map_err(|_| CoreError::Network("The live connection closed.".to_owned())),
            None => Err(CoreError::Network(
                "The live connection is not open yet.".to_owned(),
            )),
        }
    }
}

/// The standalone Relay engine.
///
/// Cheap to clone. Every UI update arrives through [`Core::subscribe`] as a
/// typed [`CoreEvent`], and on iOS through the C ABI callback.
#[derive(Clone)]
pub struct Core {
    pub(crate) inner: Arc<Inner>,
}

impl Core {
    /// Create the core. `data_dir` is supplied by the host (the app's
    /// Application Support directory on iOS).
    pub fn new(data_dir: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(&data_dir)?;
        let store = Store::open(&data_dir.join("relay-cache.sqlite"))?;
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);

        let restored = read_session_file(&data_dir);
        let inner = Inner {
            data_dir,
            store,
            events,
            session: RwLock::new(restored.as_ref().map(|stored| stored.session.clone())),
            token: RwLock::new(restored.as_ref().map(|stored| stored.token.clone())),
            call: RwLock::new(None),
            outbound: RwLock::new(None),
            open_rooms: RwLock::new(HashSet::new()),
            shutdown: AtomicBool::new(false),
            socket_started: AtomicBool::new(false),
        };
        Ok(Self {
            inner: Arc::new(inner),
        })
    }

    /// Subscribe to room, timeline, typing, call and connection updates.
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.inner.events.subscribe()
    }

    /// Restore the saved session from disk. Never fails: with no session the
    /// app shows the connect screen, and cached rooms still load.
    pub async fn bootstrap(&self) -> crate::model::BootstrapResponse {
        let session = self.inner.session.read().await.clone();
        let rooms = self.inner.store.rooms().unwrap_or_default();
        let saved_server = self.inner.store.meta("server_url").ok().flatten().is_some();
        crate::model::BootstrapResponse {
            configured: session.is_some() || saved_server,
            authenticated: session.is_some(),
            session,
            rooms,
        }
    }

    /// Save the server address before a token is known.
    pub async fn configure(&self, server_url: &str) -> Result<String, CoreError> {
        let normalized = normalize_server(server_url)?;
        self.inner.store.set_meta("server_url", &normalized)?;
        Ok(normalized)
    }

    /// Signed-in session, if any.
    pub async fn session(&self) -> Option<SessionInfo> {
        self.inner.session.read().await.clone()
    }

    /// Save the token session, load rooms and open the live connection.
    pub async fn sign_in(&self, request: SignInRequest) -> Result<SessionInfo, CoreError> {
        let server_url = normalize_server(&request.server_url)?;
        let token = request.token.trim().to_owned();
        if token.is_empty() {
            return Err(CoreError::InvalidInput(
                "Enter your access token.".to_owned(),
            ));
        }

        let client = WireClient::new(&server_url, &token)?;
        let profile = client.profile().await?;
        let user_id = profile
            .user_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or_else(|| "me".to_owned());
        let display_name = profile
            .display_name
            .filter(|name| !name.trim().is_empty())
            .or_else(|| {
                request
                    .display_name
                    .clone()
                    .filter(|name| !name.trim().is_empty())
            })
            .unwrap_or_else(|| display_from_id(&user_id));

        let device_id = self
            .inner
            .store
            .meta("device_id")
            .ok()
            .flatten()
            .unwrap_or_else(|| {
                let id = new_id("device");
                let _ = self.inner.store.set_meta("device_id", &id);
                id
            });

        let session = SessionInfo {
            user_id,
            display_name,
            server_url: server_url.clone(),
            device_id,
        };

        self.inner.store.set_meta("server_url", &server_url)?;
        write_session_file(
            &self.inner.data_dir,
            &StoredSession {
                session: session.clone(),
                token: token.clone(),
            },
        )?;

        *self.inner.session.write().await = Some(session.clone());
        *self.inner.token.write().await = Some(token);
        self.inner.shutdown.store(false, Ordering::SeqCst);
        self.inner.emit(CoreEvent::SessionChanged {
            session: Some(session.clone()),
        });

        if let Err(error) = self.refresh_rooms().await {
            self.inner.emit(CoreEvent::Error {
                message: error.to_string(),
            });
            self.inner.emit_rooms();
        }

        self.connect();
        Ok(session)
    }

    /// Clear the session, close the socket and remove cached rooms.
    pub async fn sign_out(&self) -> Result<(), CoreError> {
        self.inner.shutdown.store(true, Ordering::SeqCst);
        *self.inner.outbound.write().await = None;
        *self.inner.session.write().await = None;
        *self.inner.token.write().await = None;
        self.inner.socket_started.store(false, Ordering::SeqCst);
        *self.inner.call.write().await = None;
        self.inner.open_rooms.write().await.clear();

        let path = session_file_path(&self.inner.data_dir);
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        self.inner.store.clear()?;

        self.inner.emit(CoreEvent::SessionChanged { session: None });
        self.inner.emit(CoreEvent::CallUpdated { call: None });
        self.inner.emit(CoreEvent::SyncState {
            state: SyncPhase::Offline,
            detail: None,
        });
        self.inner.emit_rooms();
        Ok(())
    }

    /// Build a REST client from the saved session.
    pub(crate) async fn client(&self) -> Result<WireClient, CoreError> {
        let session = self
            .inner
            .session
            .read()
            .await
            .clone()
            .ok_or(CoreError::NotAuthenticated)?;
        let token = self
            .inner
            .token
            .read()
            .await
            .clone()
            .ok_or(CoreError::NotAuthenticated)?;
        WireClient::new(&session.server_url, &token)
    }

    // --- rooms -----------------------------------------------------------

    pub async fn rooms(&self) -> Vec<RoomSummary> {
        self.inner.store.rooms().unwrap_or_default()
    }

    /// Fetch the room list from the server and cache it.
    pub async fn refresh_rooms(&self) -> Result<Vec<RoomSummary>, CoreError> {
        let client = self.client().await?;
        for room in client.list_rooms().await? {
            let summary = room.to_summary();
            self.inner.store.save_room(&summary)?;
        }
        let rooms = self.inner.store.rooms()?;
        self.inner.emit(CoreEvent::RoomsUpdated {
            rooms: rooms.clone(),
        });
        Ok(rooms)
    }

    pub async fn create_room(&self, request: CreateRoomRequest) -> Result<RoomSummary, CoreError> {
        let name = request.name.trim();
        if name.is_empty() {
            return Err(CoreError::InvalidInput("Give the room a name.".to_owned()));
        }
        if name.chars().count() > 80 {
            return Err(CoreError::InvalidInput(
                "Room names are limited to 80 characters.".to_owned(),
            ));
        }
        let topic = request
            .topic
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        let invite_code = request
            .invite_code
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let client = self.client().await?;
        let room = client
            .create_room(
                name,
                topic,
                request.visibility,
                invite_code,
                request.is_space,
                request.is_direct,
            )
            .await?
            .to_summary();
        self.inner.store.save_room(&room)?;
        self.inner.emit_rooms();
        Ok(room)
    }

    /// Join a room with an invite/join code.
    pub async fn join_room(&self, code: &str) -> Result<RoomSummary, CoreError> {
        let code = code.trim();
        if code.is_empty() {
            return Err(CoreError::InvalidInput("Enter a join code.".to_owned()));
        }
        let client = self.client().await?;
        let room = client.join_room(code).await?.to_summary();
        self.inner.store.save_room(&room)?;
        self.inner.emit_rooms();
        Ok(room)
    }

    /// Open a room from the cache, then refresh it in the background.
    pub async fn open_room(&self, room_id: &str) -> Result<RoomView, CoreError> {
        if self.inner.store.room(room_id)?.is_none() {
            return Err(CoreError::RoomNotFound(room_id.to_owned()));
        }
        let messages = self.inner.store.messages(room_id, MESSAGE_PAGE)?;
        let members = self.inner.store.members(room_id)?;
        let has_more = messages.len() as u32 >= MESSAGE_PAGE;
        let call = self
            .inner
            .call
            .read()
            .await
            .clone()
            .filter(|state| state.room_id == room_id);

        self.inner
            .open_rooms
            .write()
            .await
            .insert(room_id.to_owned());

        let core = self.clone();
        let id = room_id.to_owned();
        tokio::spawn(async move {
            if let Err(error) = core.sync_room(&id).await {
                core.inner.emit(CoreEvent::Error {
                    message: error.to_string(),
                });
            }
        });

        Ok(RoomView {
            room_id: room_id.to_owned(),
            messages,
            members,
            call,
            has_more,
        })
    }

    /// Pull the newest page of history and the member list for one room.
    pub(crate) async fn sync_room(&self, room_id: &str) -> Result<(), CoreError> {
        let client = self.client().await?;
        let own = self.inner.own_user_id().await.unwrap_or_default();

        if let Ok(members) = client.members(room_id).await {
            let members: Vec<MemberSummary> = members
                .into_iter()
                .map(|member| member.to_member(&own))
                .collect();
            self.inner.store.replace_members(room_id, &members)?;
            self.inner.emit(CoreEvent::MembersUpdated {
                room_id: room_id.to_owned(),
                members,
            });
        }

        let history = client.history(room_id, None, MESSAGE_PAGE).await?;
        for wire in history {
            let message = wire.to_message(room_id, &own);
            self.inner.store.save_message(&message)?;
        }
        self.inner.push_timeline(room_id).await;
        self.inner.emit_rooms();
        Ok(())
    }

    /// Request older history. Returns `true` when the start is reached.
    pub async fn load_older(&self, room_id: &str) -> Result<bool, CoreError> {
        let client = self.client().await?;
        let own = self.inner.own_user_id().await.unwrap_or_default();
        let before = self.inner.store.earliest_timestamp(room_id)?;
        let page = client.history(room_id, before, 40).await?;
        let reached_start = page.len() < 40;
        for wire in page {
            let message = wire.to_message(room_id, &own);
            self.inner.store.save_message(&message)?;
        }
        if !reached_start {
            self.inner.store.set_meta(&format!("more:{room_id}"), "1")?;
        }
        self.inner.push_timeline(room_id).await;
        Ok(reached_start)
    }

    pub async fn members(&self, room_id: &str) -> Vec<MemberSummary> {
        self.inner.store.members(room_id).unwrap_or_default()
    }

    // --- messages --------------------------------------------------------

    /// Send a text message.
    ///
    /// The local echo is written and emitted **before** the network call, so a
    /// sent message always shows immediately with `sendState: sending`.
    pub async fn send_message(
        &self,
        room_id: &str,
        body: &str,
        reply_to: Option<&str>,
    ) -> Result<Message, CoreError> {
        let body = clean_body(body)?;
        let session = self
            .inner
            .session
            .read()
            .await
            .clone()
            .ok_or(CoreError::NotAuthenticated)?;

        let client_msg_id = new_id("cm");
        let timestamp_ms = now_ms();
        let message = Message {
            id: format!("local:{client_msg_id}"),
            client_msg_id: client_msg_id.clone(),
            server_id: None,
            room_id: room_id.to_owned(),
            sender_id: session.user_id.clone(),
            sender_name: session.display_name.clone(),
            body: body.clone(),
            is_own: true,
            is_edited: false,
            is_deleted: false,
            timestamp_ms,
            send_state: SendState::Sending,
            reply_to: None,
            attachment: None,
        };

        self.inner.store.save_message(&message)?;
        self.inner
            .store
            .touch_room(room_id, &preview(&body), timestamp_ms)?;
        self.inner.push_timeline(room_id).await;
        self.inner.emit_rooms();

        self.spawn_delivery(
            room_id.to_owned(),
            client_msg_id,
            body,
            reply_to.map(str::to_owned),
            timestamp_ms,
        );

        Ok(message)
    }

    /// Retry a message that stayed in `failed` state.
    pub async fn retry_message(
        &self,
        room_id: &str,
        client_msg_id: &str,
    ) -> Result<Message, CoreError> {
        let mut message = self
            .inner
            .store
            .message_by_client_id(room_id, client_msg_id)?
            .ok_or_else(|| CoreError::InvalidInput("That message is gone.".to_owned()))?;
        if message.send_state == SendState::Sent {
            return Ok(message);
        }
        message.send_state = SendState::Sending;
        self.inner.store.save_message(&message)?;
        self.inner.push_timeline(room_id).await;

        self.spawn_delivery(
            room_id.to_owned(),
            message.client_msg_id.clone(),
            message.body.clone(),
            message
                .reply_to
                .as_ref()
                .map(|reply| reply.message_id.clone()),
            message.timestamp_ms,
        );
        Ok(message)
    }

    /// Mark a message as failed in the cache (used when the socket drops).
    pub(crate) async fn fail_message(&self, room_id: &str, client_msg_id: &str) {
        if self
            .inner
            .store
            .set_send_state(room_id, client_msg_id, SendState::Failed)
            .is_ok()
        {
            self.inner.push_timeline(room_id).await;
        }
    }

    fn spawn_delivery(
        &self,
        room_id: String,
        client_msg_id: String,
        body: String,
        reply_to: Option<String>,
        timestamp_ms: u64,
    ) {
        let core = self.clone();
        tokio::spawn(async move {
            core.deliver(room_id, client_msg_id, body, reply_to, timestamp_ms)
                .await;
        });
    }

    async fn deliver(
        &self,
        room_id: String,
        client_msg_id: String,
        body: String,
        reply_to: Option<String>,
        timestamp_ms: u64,
    ) {
        let client = match self.client().await {
            Ok(client) => client,
            Err(error) => {
                self.fail_message(&room_id, &client_msg_id).await;
                self.inner.emit(CoreEvent::Error {
                    message: error.to_string(),
                });
                return;
            }
        };

        match client
            .send_message(
                &room_id,
                &client_msg_id,
                &body,
                reply_to.as_deref(),
                timestamp_ms,
            )
            .await
        {
            Ok(wire) => {
                let own = self.inner.own_user_id().await.unwrap_or_default();
                let mut message = wire.to_message(&room_id, &own);
                // Reconcile by the id the local echo already uses.
                message.client_msg_id = client_msg_id.clone();
                if let Ok(Some(previous)) = self
                    .inner
                    .store
                    .message_by_client_id(&room_id, &client_msg_id)
                {
                    message.reply_to = previous.reply_to;
                    message.send_state = SendState::Sent;
                    // Keep an older local timestamp if the server sent none.
                    if message.timestamp_ms == 0 {
                        message.timestamp_ms = previous.timestamp_ms;
                    }
                }
                if let Err(error) = self.inner.store.save_message(&message) {
                    self.inner.emit(CoreEvent::Error {
                        message: error.to_string(),
                    });
                    return;
                }
                self.inner
                    .store
                    .touch_room(&room_id, &preview(&message.body), message.timestamp_ms)
                    .ok();
                self.inner.push_timeline(&room_id).await;
                self.inner.emit_rooms();
            }
            Err(error) => {
                self.fail_message(&room_id, &client_msg_id).await;
                self.inner.emit(CoreEvent::Error {
                    message: format!("Message not sent: {error}"),
                });
            }
        }
    }

    /// Push typing state to the server. Best effort, so errors are dropped.
    pub async fn send_typing(&self, room_id: &str, typing: bool) {
        if let Ok(client) = self.client().await {
            let _ = client.send_typing(room_id, typing).await;
        }
    }

    // --- connection ------------------------------------------------------

    /// Open the live WebSocket. Reconnects with backoff until sign out.
    pub fn connect(&self) {
        if self.inner.socket_started.swap(true, Ordering::SeqCst) {
            return;
        }
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let (sender, receiver) = mpsc::unbounded_channel();
            *inner.outbound.write().await = Some(sender);
            socket_loop(inner.clone(), receiver).await;
        });
        self.inner.emit(CoreEvent::SyncState {
            state: SyncPhase::Connecting,
            detail: None,
        });
    }
}

/// Read frames from the server and outgoing frames from the core.
async fn socket_loop(inner: Arc<Inner>, mut outgoing: mpsc::UnboundedReceiver<String>) {
    let mut backoff = RECONNECT_MIN_SECS;

    while !inner.shutdown.load(Ordering::SeqCst) {
        let client = match build_client(&inner).await {
            Some(client) => client,
            None => break,
        };

        inner.emit(CoreEvent::SyncState {
            state: SyncPhase::Connecting,
            detail: None,
        });

        match tokio_tungstenite::connect_async(client.stream_url()).await {
            Ok((mut socket, _)) => {
                backoff = RECONNECT_MIN_SECS;
                inner.emit(CoreEvent::SyncState {
                    state: SyncPhase::Connected,
                    detail: None,
                });
                let subscribe = json!({ "type": "subscribe" }).to_string();
                let _ = socket.send(WsMessage::Text(subscribe.into())).await;

                loop {
                    tokio::select! {
                        incoming = socket.next() => match incoming {
                            Some(Ok(WsMessage::Text(text))) => {
                                handle_frame(&inner, text.as_str()).await;
                            }
                            Some(Ok(WsMessage::Ping(payload))) => {
                                let _ = socket.send(WsMessage::Pong(payload)).await;
                            }
                            Some(Ok(WsMessage::Close(_))) | None => break,
                            Some(Err(_)) => break,
                            _ => {}
                        },
                        outgoing_frame = outgoing.recv() => match outgoing_frame {
                            Some(text) => {
                                if socket
                                    .send(WsMessage::Text(text.into()))
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                            }
                            None => return,
                        },
                    }
                }
            }
            Err(error) => {
                inner.emit(CoreEvent::SyncState {
                    state: SyncPhase::Error,
                    detail: Some(error.to_string()),
                });
            }
        }

        if inner.shutdown.load(Ordering::SeqCst) {
            break;
        }
        inner.emit(CoreEvent::SyncState {
            state: SyncPhase::Offline,
            detail: None,
        });
        tokio::time::sleep(std::time::Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(RECONNECT_MAX_SECS);
    }

    inner.emit(CoreEvent::SyncState {
        state: SyncPhase::Offline,
        detail: None,
    });
}

async fn build_client(inner: &Arc<Inner>) -> Option<WireClient> {
    let session = inner.session.read().await.clone()?;
    let token = inner.token.read().await.clone()?;
    WireClient::new(&session.server_url, &token).ok()
}

async fn handle_frame(inner: &Arc<Inner>, text: &str) {
    let frame = match serde_json::from_str::<ServerFrame>(text) {
        Ok(frame) => frame,
        Err(error) => {
            inner.emit(CoreEvent::Error {
                message: format!("Could not read a server frame: {error}"),
            });
            return;
        }
    };

    let own = inner.own_user_id().await.unwrap_or_default();

    match frame {
        ServerFrame::Ready { rooms } => {
            for room in rooms {
                let summary = room.to_summary();
                let _ = inner.store.save_room(&summary);
            }
            inner.emit_rooms();
            inner.emit(CoreEvent::SyncState {
                state: SyncPhase::Connected,
                detail: None,
            });
        }
        ServerFrame::MessageNew { message } => {
            let room_id = message.room_id.clone().unwrap_or_default();
            if room_id.is_empty() {
                return;
            }
            let message = message.to_message(&room_id, &own);
            inner
                .store
                .touch_room(&room_id, &preview(&message.body), message.timestamp_ms)
                .ok();
            if inner.store.save_message(&message).is_ok() {
                inner.push_timeline_if_open(&room_id).await;
                inner.emit_rooms();
            }
        }
        ServerFrame::MessageAck {
            client_msg_id,
            message,
        } => {
            let room_id = message.room_id.clone().unwrap_or_else(|| String::new());
            let mut message = message.to_message(&room_id, &own);
            if let Some(id) = client_msg_id {
                message.client_msg_id = id;
            }
            if inner.store.save_message(&message).is_ok() {
                inner.push_timeline(&room_id).await;
                inner.emit_rooms();
            }
        }
        ServerFrame::RoomUpdated { room } => {
            let summary = room.to_summary();
            let _ = inner.store.save_room(&summary);
            inner.emit_rooms();
        }
        ServerFrame::Typing {
            room_id,
            user_id,
            display_name,
            typing,
        } => {
            let users = if typing && user_id != own {
                vec![MemberSummary {
                    display_name: display_name
                        .filter(|name| !name.trim().is_empty())
                        .unwrap_or_else(|| display_from_id(&user_id)),
                    user_id,
                    is_own: false,
                    is_online: true,
                }]
            } else {
                Vec::new()
            };
            inner.emit(CoreEvent::Typing { room_id, users });
        }
        ServerFrame::CallSignal { signal } => {
            let call = inner.call.read().await.clone();
            matches_remote_call(inner, call, &signal).await;
        }
        ServerFrame::CallState { state } => {
            if state.phase == crate::model::CallPhase::Ended {
                let _ = inner.store.clear_call(&state.room_id);
                inner.push_call(None).await;
            } else {
                let _ = inner.store.save_call(&state);
                inner.push_call(Some(state)).await;
            }
        }
        ServerFrame::Error { message } => {
            inner.emit(CoreEvent::Error {
                message: message.unwrap_or_else(|| "The server reported an error.".to_owned()),
            });
        }
        ServerFrame::Pong => {}
    }
}

/// Turn an incoming call signal into a call state change.
async fn matches_remote_call(
    inner: &Arc<Inner>,
    current: Option<CallState>,
    signal: &crate::model::CallSignal,
) {
    use crate::model::{CallDirection, CallPhase, CallSignalKind};

    inner.emit(CoreEvent::CallSignalReceived {
        signal: signal.clone(),
    });

    match signal.kind {
        CallSignalKind::Invite => {
            if current.is_some() {
                return;
            }
            let room = inner.store.room(&signal.room_id).ok().flatten();
            let members = inner.store.members(&signal.room_id).unwrap_or_default();
            let own = inner.own_user_id().await.unwrap_or_default();
            let peer = members.iter().find(|member| !member.is_own).cloned();
            let call = CallState {
                call_id: signal.call_id.clone(),
                room_id: signal.room_id.clone(),
                room_name: room
                    .as_ref()
                    .map(|room| room.name.clone())
                    .unwrap_or_else(|| "Room".to_owned()),
                peer_id: peer
                    .as_ref()
                    .map(|member| member.user_id.clone())
                    .or_else(|| signal.payload.clone())
                    .unwrap_or_else(|| own.clone()),
                peer_name: peer
                    .as_ref()
                    .map(|member| member.display_name.clone())
                    .unwrap_or_else(|| "Someone".to_owned()),
                direction: CallDirection::Incoming,
                phase: CallPhase::Ringing,
                is_video: signal
                    .payload
                    .as_deref()
                    .map(|payload| payload.contains("video"))
                    .unwrap_or(false),
                is_muted: false,
                started_at_ms: now_ms(),
            };
            let _ = inner.store.save_call(&call);
            inner.push_call(Some(call)).await;
        }
        CallSignalKind::Accept => {
            if let Some(mut call) = current {
                if call.call_id == signal.call_id {
                    call.phase = CallPhase::Active;
                    call.started_at_ms = now_ms();
                    let _ = inner.store.save_call(&call);
                    inner.push_call(Some(call)).await;
                }
            }
        }
        CallSignalKind::Reject | CallSignalKind::Hangup => {
            if let Some(call) = current {
                if call.call_id == signal.call_id {
                    let _ = inner.store.clear_call(&call.room_id);
                    inner.push_call(None).await;
                }
            }
        }
        _ => {}
    }
}

// --- helpers -------------------------------------------------------------

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

static ID_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(crate) fn new_id(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let counter = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{nanos:x}-{counter:x}")
}

fn clean_body(body: &str) -> Result<String, CoreError> {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Write a message before sending.".to_owned(),
        ));
    }
    if trimmed.len() > MAX_MESSAGE_BYTES {
        return Err(CoreError::InvalidInput(
            "The message is too long (limit 64 KB).".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

/// One-line room-list preview.
pub(crate) fn preview(body: &str) -> String {
    let single: String = body.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single.chars();
    let short: String = chars.by_ref().take(110).collect();
    if chars.next().is_some() {
        format!("{short}…")
    } else {
        short
    }
}

fn normalize_server(input: &str) -> Result<String, CoreError> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Enter your server address, for example https://chat.example.com".to_owned(),
        ));
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(CoreError::InvalidInput(
            "The server address must start with https:// or http://".to_owned(),
        ));
    }
    if trimmed.contains(char::is_whitespace) {
        return Err(CoreError::InvalidInput(
            "The server address must not contain spaces.".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn session_file_path(data_dir: &PathBuf) -> PathBuf {
    data_dir.join("session.json")
}

fn read_session_file(data_dir: &PathBuf) -> Option<StoredSession> {
    let raw = std::fs::read_to_string(session_file_path(data_dir)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_session_file(data_dir: &PathBuf, stored: &StoredSession) -> Result<(), CoreError> {
    std::fs::create_dir_all(data_dir)?;
    let path = session_file_path(data_dir);
    let json = serde_json::to_vec(stored)?;
    std::fs::write(&path, json)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

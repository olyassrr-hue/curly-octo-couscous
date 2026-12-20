use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::{Deserialize, Serialize};
use tokio::sync::{broadcast, Mutex as AsyncMutex};

use crate::{
    error::CoreError,
    events::CoreEvent,
    model::{
        BootstrapResponse, CreateRoomRequest, MediaKind, MemberSummary, Message, RoomSummary,
        RoomView, SendState, SessionInfo, SyncPhase,
    },
    protocol::{email_for_name, AuthTokens, Conn, Outgoing, Supabase},
    MAX_MEDIA_BYTES, MAX_MESSAGE_BYTES,
};

/// How many recent messages one room loads.
const RECENT_MESSAGES: u32 = 80;
const SESSION_FILE: &str = "session.json";

/// What the app sends to `signIn`: the Supabase project, the name and the
/// password. There is no email: the app makes an internal address from the
/// name, and Supabase keeps the password.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignInRequest {
    pub project_url: String,
    pub anon_key: String,
    pub display_name: String,
    #[serde(default)]
    pub password: String,
}

/// The engine. Cheap to clone: all state lives behind an `Arc`.
#[derive(Clone)]
pub struct Core {
    inner: Arc<Inner>,
}

struct Inner {
    http: Supabase,
    data_dir: PathBuf,
    session: AsyncMutex<StoredSession>,
    cache: Mutex<Cache>,
    events: broadcast::Sender<CoreEvent>,
}

/// The saved session: Supabase project, tokens and local identity.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSession {
    #[serde(default)]
    project_url: String,
    #[serde(default)]
    anon_key: String,
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    refresh_token: String,
    #[serde(default)]
    user_id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    device_id: String,
}

impl StoredSession {
    fn info(&self) -> SessionInfo {
        SessionInfo {
            user_id: self.user_id.clone(),
            display_name: self.display_name.clone(),
            project_url: self.project_url.clone(),
            device_id: self.device_id.clone(),
        }
    }
}

#[derive(Default)]
struct Cache {
    rooms: Vec<RoomSummary>,
    timelines: HashMap<String, Vec<Message>>,
    members: HashMap<String, Vec<MemberSummary>>,
}

impl Core {
    /// Opens the core for a writable data directory.
    pub fn new(data_dir: PathBuf) -> Result<Self, CoreError> {
        std::fs::create_dir_all(&data_dir)?;
        let session = read_session(&data_dir);
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            inner: Arc::new(Inner {
                http: Supabase::new()?,
                data_dir,
                session: AsyncMutex::new(session),
                cache: Mutex::new(Cache::default()),
                events,
            }),
        })
    }

    /// Stream of typed events for the host UI.
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.inner.events.subscribe()
    }

    // MARK: - Startup and session

    /// Restores the saved project and session, and returns the cached rooms.
    pub async fn bootstrap(&self) -> BootstrapResponse {
        let session = self.inner.session.lock().await.clone();
        let rooms = self
            .inner
            .cache
            .lock()
            .map(|cache| cache.rooms.clone())
            .unwrap_or_default();
        let authenticated = !session.access_token.is_empty() && !session.user_id.is_empty();
        BootstrapResponse {
            configured: !session.project_url.is_empty(),
            authenticated,
            session: if authenticated {
                Some(session.info())
            } else {
                None
            },
            rooms,
        }
    }

    /// Stores the Supabase project without signing in.
    pub async fn configure(&self, project_url: &str, anon_key: &str) -> Result<bool, CoreError> {
        let project_url = normalize_url(project_url)?;
        let anon_key = check_key(anon_key)?;

        let mut session = self.inner.session.lock().await;
        if session.project_url != project_url || session.anon_key != anon_key {
            session.access_token.clear();
            session.refresh_token.clear();
            session.user_id.clear();
        }
        session.project_url = project_url;
        session.anon_key = anon_key;
        Ok(true)
    }

    pub async fn session(&self) -> Option<SessionInfo> {
        let session = self.inner.session.lock().await;
        if session.access_token.is_empty() || session.user_id.is_empty() {
            None
        } else {
            Some(session.info())
        }
    }

    /// Signs in with a name and a password, saves the name and loads the room
    /// list. A name the project has not seen yet makes the account.
    pub async fn sign_in(&self, request: SignInRequest) -> Result<SessionInfo, CoreError> {
        let project_url = normalize_url(&request.project_url)?;
        let anon_key = check_key(&request.anon_key)?;
        let display_name = {
            let name = request.display_name.trim();
            if name.is_empty() {
                "Me".to_owned()
            } else {
                name.to_owned()
            }
        };

        let mut session = self.inner.session.lock().await;
        let same_project = session.project_url == project_url && session.anon_key == anon_key;
        if !same_project {
            session.access_token.clear();
            session.refresh_token.clear();
            session.user_id.clear();
        }
        session.project_url = project_url.clone();
        session.anon_key = anon_key.clone();
        session.display_name = display_name.clone();
        if session.device_id.is_empty() {
            session.device_id = uuid::Uuid::new_v4().to_string();
        }

        if session.access_token.is_empty() || session.user_id.is_empty() {
            let tokens = self
                .start_session(&project_url, &anon_key, &display_name, &request.password)
                .await?;
            let Some(user_id) = tokens.user_id else {
                return Err(CoreError::server("Supabase did not return a user id."));
            };
            session.user_id = user_id;
            session.access_token = tokens.access_token;
            session.refresh_token = tokens.refresh_token;
        }

        let user_id = session.user_id.clone();
        let conn = Conn {
            project_url: project_url.clone(),
            anon_key: anon_key.clone(),
            access_token: session.access_token.clone(),
        };

        match self
            .inner
            .http
            .upsert_profile(&conn, &user_id, &display_name)
            .await
        {
            Ok(()) => {}
            Err(CoreError::Unauthorized) => {
                if session.refresh_token.is_empty() {
                    return Err(CoreError::NotAuthenticated);
                }
                let tokens = self
                    .inner
                    .http
                    .refresh(&project_url, &anon_key, &session.refresh_token)
                    .await?;
                session.access_token = tokens.access_token;
                if !tokens.refresh_token.is_empty() {
                    session.refresh_token = tokens.refresh_token;
                }
                let fresh = Conn {
                    project_url: project_url.clone(),
                    anon_key: anon_key.clone(),
                    access_token: session.access_token.clone(),
                };
                self.inner
                    .http
                    .upsert_profile(&fresh, &user_id, &display_name)
                    .await?;
            }
            Err(error) => return Err(error),
        }

        write_session(&self.inner.data_dir, &session)?;
        let info = session.info();
        drop(session);

        self.emit(CoreEvent::SessionChanged {
            session: Some(info.clone()),
        });
        self.emit(CoreEvent::SyncState {
            state: SyncPhase::Connected,
            detail: None,
        });
        let _ = self.refresh_rooms().await;
        Ok(info)
    }

    /// Signs in, or makes the account when the name is new.
    ///
    /// The name maps to one fixed internal address, so the same name and the
    /// same password reach the same account on any phone.
    async fn start_session(
        &self,
        project_url: &str,
        anon_key: &str,
        display_name: &str,
        password: &str,
    ) -> Result<AuthTokens, CoreError> {
        if display_name.chars().count() < 2 {
            return Err(CoreError::invalid("Use a name with at least 2 letters."));
        }
        if display_name.chars().count() > 32 {
            return Err(CoreError::invalid("Use a name shorter than 32 letters."));
        }
        let password = password.trim();
        if password.chars().count() < 6 {
            return Err(CoreError::invalid(
                "Use a password with at least 6 characters.",
            ));
        }
        if password.chars().count() > 72 {
            return Err(CoreError::invalid(
                "Use a password shorter than 72 characters.",
            ));
        }

        let email = email_for_name(display_name);
        match self
            .inner
            .http
            .sign_in_with_password(project_url, anon_key, &email, password)
            .await
        {
            Ok(tokens) if !tokens.access_token.is_empty() => Ok(tokens),
            Ok(_) => Err(needs_confirmation()),
            Err(error) if error.auth_code() == "email_not_confirmed" => {
                // The name was made while the project still mailed a
                // confirmation link. Turning that off fixes it.
                Err(needs_confirmation())
            }
            Err(error) if error.auth_code() == "invalid_credentials" => {
                // Either the name is new or the password is wrong. Try to make
                // the account; an existing name answers `user_already_exists`.
                match self
                    .inner
                    .http
                    .sign_up_with_password(project_url, anon_key, &email, password, display_name)
                    .await
                {
                    Ok(tokens) if !tokens.access_token.is_empty() => Ok(tokens),
                    Ok(_) => Err(needs_confirmation()),
                    Err(second) if second.auth_code() == "user_already_exists" => {
                        Err(CoreError::invalid(
                            "That name is taken and the password is different. Use the password you picked before, or choose another name.",
                        ))
                    }
                    Err(second) => Err(second),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub async fn sign_out(&self) -> Result<(), CoreError> {
        let mut session = self.inner.session.lock().await;
        session.access_token.clear();
        session.refresh_token.clear();
        session.user_id.clear();
        write_session(&self.inner.data_dir, &session)?;
        drop(session);

        if let Ok(mut cache) = self.inner.cache.lock() {
            *cache = Cache::default();
        }
        self.emit(CoreEvent::SessionChanged { session: None });
        self.emit(CoreEvent::SyncState {
            state: SyncPhase::Offline,
            detail: None,
        });
        self.emit(CoreEvent::RoomsUpdated { rooms: Vec::new() });
        Ok(())
    }

    // MARK: - Rooms

    /// Rooms from the last answer, for an instant paint.
    pub fn rooms(&self) -> Vec<RoomSummary> {
        self.inner
            .cache
            .lock()
            .map(|cache| cache.rooms.clone())
            .unwrap_or_default()
    }

    pub async fn refresh_rooms(&self) -> Result<Vec<RoomSummary>, CoreError> {
        match self.fetch_rooms().await {
            Ok(rooms) => {
                if let Ok(mut cache) = self.inner.cache.lock() {
                    cache.rooms = rooms.clone();
                }
                self.emit(CoreEvent::RoomsUpdated {
                    rooms: rooms.clone(),
                });
                self.emit(CoreEvent::SyncState {
                    state: SyncPhase::Connected,
                    detail: None,
                });
                Ok(rooms)
            }
            Err(error) => {
                self.emit(CoreEvent::SyncState {
                    state: SyncPhase::Error,
                    detail: Some(error.to_string()),
                });
                Err(error)
            }
        }
    }

    pub async fn create_room(&self, request: CreateRoomRequest) -> Result<RoomSummary, CoreError> {
        let conn = self.conn().await?;
        let room_id = match self.inner.http.create_room(&conn, &request).await {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.inner.http.create_room(&fresh, &request).await
            }
            other => other,
        }?;

        let rooms = self.refresh_rooms().await?;
        rooms
            .into_iter()
            .find(|room| room.id == room_id)
            .ok_or(CoreError::RoomNotFound(room_id))
    }

    pub async fn join_room(&self, code: &str) -> Result<RoomSummary, CoreError> {
        let code = code.trim().to_lowercase();
        if code.is_empty() {
            return Err(CoreError::invalid("Type the invite code first."));
        }

        let conn = self.conn().await?;
        let room_id = match self.inner.http.join_room(&conn, &code).await {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.inner.http.join_room(&fresh, &code).await
            }
            other => other,
        }?;

        let rooms = self.refresh_rooms().await?;
        rooms
            .into_iter()
            .find(|room| room.id == room_id)
            .ok_or(CoreError::RoomNotFound(room_id))
    }

    // MARK: - Messages

    pub async fn open_room(&self, room_id: &str) -> Result<RoomView, CoreError> {
        let messages = self.fetch_messages(room_id, RECENT_MESSAGES).await?;
        let members = self.fetch_members(room_id).await?;

        if let Ok(mut cache) = self.inner.cache.lock() {
            cache.timelines.insert(room_id.to_owned(), messages.clone());
            cache.members.insert(room_id.to_owned(), members.clone());
        }
        self.emit(CoreEvent::TimelineUpdated {
            room_id: room_id.to_owned(),
            messages: messages.clone(),
        });
        self.emit(CoreEvent::MembersUpdated {
            room_id: room_id.to_owned(),
            members: members.clone(),
        });

        Ok(RoomView {
            room_id: room_id.to_owned(),
            messages,
            members,
        })
    }

    /// The Supabase window has no paging yet, so there is never more history.
    pub async fn load_older(&self, _room_id: &str) -> Result<bool, CoreError> {
        Ok(false)
    }

    pub fn members(&self, room_id: &str) -> Vec<MemberSummary> {
        self.inner
            .cache
            .lock()
            .ok()
            .and_then(|cache| cache.members.get(room_id).cloned())
            .unwrap_or_default()
    }

    /// Sends words. Writes the local echo first, then posts the row. The saved
    /// row replaces the echo in place by `client_msg_id`.
    pub async fn send_message(&self, room_id: &str, body: &str) -> Result<Message, CoreError> {
        let body = body.trim();
        if body.is_empty() {
            return Err(CoreError::invalid("Type a message first."));
        }
        if body.len() > MAX_MESSAGE_BYTES {
            return Err(CoreError::invalid("That message is too long."));
        }
        self.send_entry(room_id, body, MediaKind::Text, None, None)
            .await
    }

    /// Uploads a picture or a voice note, then posts the message that points
    /// at it. `file_path` is a local file the app wrote in a temporary folder.
    pub async fn send_media(
        &self,
        room_id: &str,
        kind: &str,
        file_path: &str,
        content_type: &str,
        duration_ms: Option<i32>,
    ) -> Result<Message, CoreError> {
        let kind = match kind.trim().to_lowercase().as_str() {
            "image" => MediaKind::Image,
            "audio" => MediaKind::Audio,
            other => return Err(CoreError::invalid(format!("Unknown file kind: {other}"))),
        };
        let content_type = allowed_content_type(content_type)?;

        let path = std::path::Path::new(file_path);
        let meta = std::fs::metadata(path)?;
        if meta.is_dir() {
            return Err(CoreError::invalid("That path is a folder, not a file."));
        }
        if meta.len() == 0 {
            return Err(CoreError::invalid("The file is empty."));
        }
        if meta.len() > MAX_MEDIA_BYTES {
            return Err(CoreError::invalid(
                "That file is too big. Keep it under 25 MB.",
            ));
        }

        let session = self.inner.session.lock().await.clone();
        if session.access_token.is_empty() || session.user_id.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }

        let bytes = std::fs::read(path)?;
        let object_path = format!(
            "{}/{}/{}.{}",
            session.user_id,
            room_id,
            uuid::Uuid::new_v4(),
            extension_for(content_type)
        );
        let conn = Conn {
            project_url: session.project_url.clone(),
            anon_key: session.anon_key.clone(),
            access_token: session.access_token.clone(),
        };
        self.upload_file(&conn, &object_path, bytes, content_type)
            .await?;

        self.send_entry(room_id, "", kind, Some(object_path), duration_ms)
            .await
    }

    /// A short-lived link to one stored file, so the app can draw it or play
    /// it. The bucket is private; this link is the only way in.
    pub async fn media_url(&self, media_path: &str) -> Result<String, CoreError> {
        if media_path.trim().is_empty() {
            return Err(CoreError::invalid("That message has no file."));
        }
        let conn = self.conn().await?;
        match self.inner.http.sign_media(&conn, media_path, 3600).await {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.inner.http.sign_media(&fresh, media_path, 3600).await
            }
            other => other,
        }
    }

    async fn send_entry(
        &self,
        room_id: &str,
        body: &str,
        kind: MediaKind,
        media_path: Option<String>,
        duration_ms: Option<i32>,
    ) -> Result<Message, CoreError> {
        let session = self.inner.session.lock().await.clone();
        if session.access_token.is_empty() || session.user_id.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }

        let client_msg_id = uuid::Uuid::new_v4().to_string();
        let local = Message {
            id: format!("local:{client_msg_id}"),
            client_msg_id: client_msg_id.clone(),
            room_id: room_id.to_owned(),
            author_id: session.user_id.clone(),
            author_name: session.display_name.clone(),
            body: body.to_owned(),
            created_at: now_iso(),
            send_state: SendState::Sending,
            media_kind: kind.as_str().to_owned(),
            media_path: media_path.clone(),
            media_duration_ms: duration_ms,
        };
        self.cache_message(local);
        self.emit_timeline(room_id);

        match self
            .post_message(
                room_id,
                &session,
                body,
                kind,
                media_path.as_deref(),
                duration_ms,
                &client_msg_id,
            )
            .await
        {
            Ok(saved) => {
                self.replace_message(room_id, &client_msg_id, saved.clone());
                self.emit_timeline(room_id);
                Ok(saved)
            }
            Err(error) => {
                self.set_state(room_id, &client_msg_id, SendState::Failed);
                self.emit_timeline(room_id);
                Err(error)
            }
        }
    }

    pub async fn retry_message(
        &self,
        room_id: &str,
        client_msg_id: &str,
    ) -> Result<Message, CoreError> {
        let existing = self
            .inner
            .cache
            .lock()
            .ok()
            .and_then(|cache| {
                cache
                    .timelines
                    .get(room_id)
                    .and_then(|list| list.iter().find(|m| m.client_msg_id == client_msg_id))
                    .cloned()
            })
            .ok_or_else(|| CoreError::invalid("That message is gone. Reopen the room."))?;

        if existing.send_state == SendState::Sent {
            return Ok(existing);
        }

        let session = self.inner.session.lock().await.clone();
        if session.access_token.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }

        self.set_state(room_id, client_msg_id, SendState::Sending);
        self.emit_timeline(room_id);

        let kind = match existing.media_kind.as_str() {
            "image" => MediaKind::Image,
            "audio" => MediaKind::Audio,
            _ => MediaKind::Text,
        };
        match self
            .post_message(
                room_id,
                &session,
                &existing.body,
                kind,
                existing.media_path.as_deref(),
                existing.media_duration_ms,
                client_msg_id,
            )
            .await
        {
            Ok(saved) => {
                self.replace_message(room_id, client_msg_id, saved.clone());
                self.emit_timeline(room_id);
                Ok(saved)
            }
            Err(error) => {
                self.set_state(room_id, client_msg_id, SendState::Failed);
                self.emit_timeline(room_id);
                Err(error)
            }
        }
    }

    // MARK: - Network

    async fn conn(&self) -> Result<Conn, CoreError> {
        let session = self.inner.session.lock().await;
        if session.project_url.is_empty() {
            return Err(CoreError::NotConfigured);
        }
        if session.access_token.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }
        Ok(Conn {
            project_url: session.project_url.clone(),
            anon_key: session.anon_key.clone(),
            access_token: session.access_token.clone(),
        })
    }

    /// Swaps the refresh token for a fresh access token after a 401.
    async fn recover(&self, stale: &Conn) -> Result<Conn, CoreError> {
        let mut session = self.inner.session.lock().await;
        if session.refresh_token.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }
        let tokens = self
            .inner
            .http
            .refresh(&stale.project_url, &stale.anon_key, &session.refresh_token)
            .await?;
        session.access_token = tokens.access_token;
        if !tokens.refresh_token.is_empty() {
            session.refresh_token = tokens.refresh_token;
        }
        write_session(&self.inner.data_dir, &session)?;
        Ok(Conn {
            project_url: session.project_url.clone(),
            anon_key: session.anon_key.clone(),
            access_token: session.access_token.clone(),
        })
    }

    async fn fetch_rooms(&self) -> Result<Vec<RoomSummary>, CoreError> {
        let conn = self.conn().await?;
        match self.inner.http.rooms(&conn).await {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.inner.http.rooms(&fresh).await
            }
            other => other,
        }
    }

    async fn fetch_messages(&self, room_id: &str, limit: u32) -> Result<Vec<Message>, CoreError> {
        let conn = self.conn().await?;
        match self.inner.http.messages(&conn, room_id, limit).await {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.inner.http.messages(&fresh, room_id, limit).await
            }
            other => other,
        }
    }

    async fn fetch_members(&self, room_id: &str) -> Result<Vec<MemberSummary>, CoreError> {
        let session = self.inner.session.lock().await.clone();
        let own_id = session.user_id.clone();
        let conn = self.conn().await?;
        match self.inner.http.members(&conn, room_id, &own_id).await {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.inner.http.members(&fresh, room_id, &own_id).await
            }
            other => other,
        }
    }

    async fn upload_file(
        &self,
        conn: &Conn,
        object_path: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), CoreError> {
        match self
            .inner
            .http
            .upload_media(conn, object_path, bytes.clone(), content_type)
            .await
        {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(conn).await?;
                self.inner
                    .http
                    .upload_media(&fresh, object_path, bytes, content_type)
                    .await
            }
            other => other,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn post_message(
        &self,
        room_id: &str,
        session: &StoredSession,
        body: &str,
        kind: MediaKind,
        media_path: Option<&str>,
        duration_ms: Option<i32>,
        client_msg_id: &str,
    ) -> Result<Message, CoreError> {
        let conn = Conn {
            project_url: session.project_url.clone(),
            anon_key: session.anon_key.clone(),
            access_token: session.access_token.clone(),
        };
        match self
            .post_with(
                &conn,
                room_id,
                session,
                body,
                kind,
                media_path,
                duration_ms,
                client_msg_id,
            )
            .await
        {
            Err(CoreError::Unauthorized) => {
                let fresh = self.recover(&conn).await?;
                self.post_with(
                    &fresh,
                    room_id,
                    session,
                    body,
                    kind,
                    media_path,
                    duration_ms,
                    client_msg_id,
                )
                .await
            }
            other => other,
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn post_with(
        &self,
        conn: &Conn,
        room_id: &str,
        session: &StoredSession,
        body: &str,
        kind: MediaKind,
        media_path: Option<&str>,
        duration_ms: Option<i32>,
        client_msg_id: &str,
    ) -> Result<Message, CoreError> {
        let draft = Outgoing {
            body,
            media_kind: kind.as_str(),
            media_path,
            media_duration_ms: duration_ms,
        };
        self.inner
            .http
            .send_message(
                conn,
                room_id,
                &session.user_id,
                &session.display_name,
                client_msg_id,
                &draft,
            )
            .await
    }

    // MARK: - Cache and events

    fn emit(&self, event: CoreEvent) {
        let _ = self.inner.events.send(event);
    }

    fn cache_message(&self, message: Message) {
        if let Ok(mut cache) = self.inner.cache.lock() {
            cache
                .timelines
                .entry(message.room_id.clone())
                .or_default()
                .push(message);
        }
    }

    fn replace_message(&self, room_id: &str, client_msg_id: &str, saved: Message) {
        if let Ok(mut cache) = self.inner.cache.lock() {
            let list = cache.timelines.entry(room_id.to_owned()).or_default();
            match list
                .iter()
                .position(|message| message.client_msg_id == client_msg_id)
            {
                Some(index) => list[index] = saved,
                None => list.push(saved),
            }
        }
    }

    fn set_state(&self, room_id: &str, client_msg_id: &str, state: SendState) {
        if let Ok(mut cache) = self.inner.cache.lock() {
            if let Some(list) = cache.timelines.get_mut(room_id) {
                if let Some(message) = list
                    .iter_mut()
                    .find(|message| message.client_msg_id == client_msg_id)
                {
                    message.send_state = state;
                }
            }
        }
    }

    fn emit_timeline(&self, room_id: &str) {
        let messages = self
            .inner
            .cache
            .lock()
            .ok()
            .and_then(|cache| cache.timelines.get(room_id).cloned())
            .unwrap_or_default();
        self.emit(CoreEvent::TimelineUpdated {
            room_id: room_id.to_owned(),
            messages,
        });
    }
}

// MARK: - Files

fn read_session(data_dir: &Path) -> StoredSession {
    std::fs::read_to_string(data_dir.join(SESSION_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_session(data_dir: &Path, session: &StoredSession) -> Result<(), CoreError> {
    let path = data_dir.join(SESSION_FILE);
    let text = serde_json::to_string_pretty(session)?;
    std::fs::write(&path, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn normalize_url(text: &str) -> Result<String, CoreError> {
    let mut value = text.trim().trim_end_matches('/').to_owned();
    if value.is_empty() {
        return Err(CoreError::invalid("Paste your Supabase project URL."));
    }
    if !value.starts_with("http") {
        value = format!("https://{value}");
    }
    if !value.contains('.') {
        return Err(CoreError::invalid(
            "That project URL is not valid. It looks like https://abcd.supabase.co",
        ));
    }
    Ok(value)
}

fn check_key(anon_key: &str) -> Result<String, CoreError> {
    let key = anon_key.trim().to_owned();
    if key.len() < 20 {
        return Err(CoreError::invalid(
            "That anon key looks too short. Copy the anon public key again.",
        ));
    }
    Ok(key)
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// The bucket accepts these file types only.
fn allowed_content_type(value: &str) -> Result<&'static str, CoreError> {
    let base = value.split(';').next().unwrap_or("").trim().to_lowercase();
    match base.as_str() {
        "image/jpeg" => Ok("image/jpeg"),
        "image/png" => Ok("image/png"),
        "image/heic" => Ok("image/heic"),
        "image/webp" => Ok("image/webp"),
        "audio/mp4" => Ok("audio/mp4"),
        "audio/m4a" => Ok("audio/m4a"),
        "audio/x-m4a" => Ok("audio/x-m4a"),
        "audio/aac" => Ok("audio/aac"),
        other => Err(CoreError::invalid(format!(
            "The app cannot send {other} files."
        ))),
    }
}

fn extension_for(content_type: &str) -> &'static str {
    match content_type {
        "image/png" => "png",
        "image/heic" => "heic",
        "image/webp" => "webp",
        "image/jpeg" => "jpg",
        _ => "m4a",
    }
}

fn needs_confirmation() -> CoreError {
    CoreError::invalid(
        "This Supabase project still asks people to confirm by email. Open Authentication, then Sign In / Providers, then Email, turn off Confirm email, tap Save, and try again.",
    )
}

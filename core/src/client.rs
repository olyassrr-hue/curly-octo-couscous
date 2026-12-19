use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use matrix_sdk::{
    authentication::matrix::MatrixSession, config::SyncSettings,
    event_handler::EventHandlerDropGuard, Client, LoopCtrl,
};
use matrix_sdk_ui::timeline::Timeline;
use serde::{Deserialize, Serialize};
use tokio::{
    sync::{broadcast, Mutex, RwLock},
    task::JoinHandle,
};

use crate::{
    convert::localpart,
    error::CoreError,
    events::CoreEvent,
    model::{BootstrapResponse, RoomSummary, SessionInfo, SyncPhase},
    rooms::collect_rooms,
};

/// Fixed passphrase for the local encrypted SQLite store. It protects the
/// database file at rest; it is not a substitute for OS keychain storage.
const STORE_PASSPHRASE: &str = "relay-matrix-store-v1";
const EVENT_CHANNEL_CAPACITY: usize = 512;
const INITIAL_SYNC_TIMEOUT: Duration = Duration::from_secs(12);

/// Credentials for a password login. The password is never written to disk.
#[derive(Clone, Debug)]
pub struct LoginRequest {
    pub homeserver: String,
    pub username: String,
    pub password: String,
}

#[derive(Serialize, Deserialize)]
struct StoredSession {
    homeserver: String,
    store_id: String,
    session: MatrixSession,
}

pub(crate) struct Inner {
    data_dir: PathBuf,
    events: broadcast::Sender<CoreEvent>,
    pub(crate) active: RwLock<Option<Arc<Active>>>,
}

impl Inner {
    pub(crate) fn emit(&self, event: CoreEvent) {
        // No receivers is fine: the UI may not be attached yet.
        let _ = self.events.send(event);
    }

    fn session_path(&self) -> PathBuf {
        self.data_dir.join("session.json")
    }

    fn stores_dir(&self) -> PathBuf {
        self.data_dir.join("stores")
    }

    fn store_dir(&self, store_id: &str) -> PathBuf {
        self.stores_dir().join(store_id)
    }
}

pub(crate) struct Active {
    pub(crate) client: Client,
    pub(crate) session: SessionInfo,
    store_id: String,
    pub(crate) rooms: Mutex<HashMap<matrix_sdk::ruma::OwnedRoomId, Arc<RoomSession>>>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

/// A timeline and its background tasks, created the first time a room opens.
pub(crate) struct RoomSession {
    pub(crate) timeline: Arc<Timeline>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    _typing_guard: EventHandlerDropGuard,
}

impl RoomSession {
    pub(crate) fn new(
        timeline: Arc<Timeline>,
        tasks: Vec<JoinHandle<()>>,
        typing_guard: EventHandlerDropGuard,
    ) -> Self {
        Self {
            timeline,
            tasks: Mutex::new(tasks),
            _typing_guard: typing_guard,
        }
    }

    pub(crate) async fn abort(&self) {
        let mut tasks = self.tasks.lock().await;
        for task in tasks.drain(..) {
            task.abort();
        }
    }
}

impl Active {
    async fn abort_background(&self) {
        let sessions: Vec<Arc<RoomSession>> = {
            let mut rooms = self.rooms.lock().await;
            rooms.drain().map(|(_, session)| session).collect()
        };
        for session in sessions {
            session.abort().await;
        }

        let tasks: Vec<JoinHandle<()>> = {
            let mut tasks = self.tasks.lock().await;
            tasks.drain(..).collect()
        };
        for task in tasks {
            task.abort();
        }
    }
}

/// The Matrix engine used by every Relay shell.
///
/// `MatrixCore` is cheap to clone and safe to share across tasks. All UI
/// updates arrive through [`MatrixCore::subscribe`] as typed [`CoreEvent`]s.
#[derive(Clone)]
pub struct MatrixCore {
    pub(crate) inner: Arc<Inner>,
}

impl MatrixCore {
    /// Create the core. `data_dir` is supplied by the host (for example the
    /// Tauri app-data directory); the core never guesses OS-specific paths.
    pub fn new(data_dir: impl Into<PathBuf>) -> Result<Self, CoreError> {
        let data_dir = data_dir.into();
        std::fs::create_dir_all(data_dir.join("stores"))?;
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        Ok(Self {
            inner: Arc::new(Inner {
                data_dir,
                events,
                active: RwLock::new(None),
            }),
        })
    }

    /// Subscribe to room, timeline, typing and sync updates.
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.inner.events.subscribe()
    }

    pub(crate) async fn active(&self) -> Result<Arc<Active>, CoreError> {
        self.inner
            .active
            .read()
            .await
            .clone()
            .ok_or(CoreError::NotAuthenticated)
    }

    /// Restore the saved session, if one exists and the store can be opened.
    /// This does not fail when there is no saved session.
    pub async fn bootstrap(&self) -> BootstrapResponse {
        if let Some(active) = self.inner.active.read().await.clone() {
            return BootstrapResponse {
                authenticated: true,
                session: Some(active.session.clone()),
            };
        }

        let path = self.inner.session_path();
        let raw = match tokio::fs::read_to_string(&path).await {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return BootstrapResponse {
                    authenticated: false,
                    session: None,
                };
            }
            Err(error) => {
                self.inner.emit(CoreEvent::Error {
                    message: format!("Could not read the saved session: {error}"),
                });
                return BootstrapResponse {
                    authenticated: false,
                    session: None,
                };
            }
        };

        let stored: StoredSession = match serde_json::from_str(&raw) {
            Ok(stored) => stored,
            Err(error) => {
                self.inner.emit(CoreEvent::Error {
                    message: format!("Saved session is damaged and was removed: {error}"),
                });
                let _ = tokio::fs::remove_file(&path).await;
                return BootstrapResponse {
                    authenticated: false,
                    session: None,
                };
            }
        };

        match self.restore(stored).await {
            Ok(active) => BootstrapResponse {
                authenticated: true,
                session: Some(active.session.clone()),
            },
            Err(error) => {
                self.inner.emit(CoreEvent::Error {
                    message: format!("Could not restore the session. Sign in again. ({error})"),
                });
                let _ = tokio::fs::remove_file(&path).await;
                self.inner.emit(CoreEvent::SessionChanged { session: None });
                BootstrapResponse {
                    authenticated: false,
                    session: None,
                }
            }
        }
    }

    async fn restore(&self, stored: StoredSession) -> Result<Arc<Active>, CoreError> {
        let store_dir = self.inner.store_dir(&stored.store_id);
        let client = build_client(&stored.homeserver, &store_dir).await?;
        client.restore_session(stored.session.clone()).await?;

        let display_name = client.account().get_display_name().await.ok().flatten();
        self.activate(
            client,
            stored.homeserver,
            stored.store_id,
            stored.session,
            display_name,
        )
        .await
    }

    /// Sign in with a Matrix username and password, save the session, run the
    /// first sync and start the background sync loop.
    pub async fn login(&self, request: LoginRequest) -> Result<SessionInfo, CoreError> {
        if self.inner.active.read().await.is_some() {
            return Err(CoreError::AlreadyAuthenticated);
        }

        let homeserver = normalize_homeserver(&request.homeserver)?;
        let username = request.username.trim().to_owned();
        let password = request.password;
        if username.is_empty() {
            return Err(CoreError::InvalidInput(
                "Enter your Matrix username.".to_owned(),
            ));
        }
        if password.is_empty() {
            return Err(CoreError::InvalidInput(
                "Enter your Matrix password.".to_owned(),
            ));
        }

        let store_id = new_store_id();
        let store_dir = self.inner.store_dir(&store_id);
        let client = build_client(&homeserver, &store_dir).await?;

        client
            .matrix_auth()
            .login_username(&username, &password)
            .initial_device_display_name("Relay")
            .send()
            .await?;

        let session = client
            .matrix_auth()
            .session()
            .ok_or_else(|| CoreError::other("The homeserver did not return a session."))?;

        let stored = StoredSession {
            homeserver: homeserver.clone(),
            store_id,
            session: session.clone(),
        };
        save_session(&self.inner, &stored).await?;

        let display_name = client.account().get_display_name().await.ok().flatten();
        let active = self
            .activate(client, homeserver, stored.store_id, session, display_name)
            .await?;
        Ok(active.session.clone())
    }

    async fn activate(
        &self,
        client: Client,
        homeserver: String,
        store_id: String,
        session: MatrixSession,
        display_name: Option<String>,
    ) -> Result<Arc<Active>, CoreError> {
        let user_id = session.meta.user_id.clone();
        let session_info = SessionInfo {
            user_id: user_id.to_string(),
            display_name: display_name
                .filter(|name| !name.trim().is_empty())
                .or_else(|| Some(localpart(&user_id))),
            homeserver,
            device_id: session.meta.device_id.to_string(),
        };

        let active = Arc::new(Active {
            client: client.clone(),
            session: session_info.clone(),
            store_id,
            rooms: Mutex::new(HashMap::new()),
            tasks: Mutex::new(Vec::new()),
        });
        *self.inner.active.write().await = Some(active.clone());

        self.inner.emit(CoreEvent::SessionChanged {
            session: Some(session_info),
        });
        self.inner.emit(CoreEvent::SyncState {
            state: SyncPhase::Connecting,
            detail: None,
        });

        // The first sync populates the room list. A network failure here is not
        // fatal: the background loop keeps retrying and cached rooms still show.
        match client
            .sync_once(SyncSettings::default().timeout(INITIAL_SYNC_TIMEOUT))
            .await
        {
            Ok(_) => self.inner.emit(CoreEvent::SyncState {
                state: SyncPhase::Syncing,
                detail: None,
            }),
            Err(error) => self.inner.emit(CoreEvent::SyncState {
                state: SyncPhase::Error,
                detail: Some(error.to_string()),
            }),
        }

        let rooms = collect_rooms(&client).await;
        self.inner.emit(CoreEvent::RoomsUpdated { rooms });

        let task = spawn_sync_loop(Arc::downgrade(&self.inner), client);
        active.tasks.lock().await.push(task);

        Ok(active)
    }

    /// Sign out, stop background tasks and remove the local session and store.
    pub async fn logout(&self) -> Result<(), CoreError> {
        let active = self.inner.active.write().await.take();
        let mut store_to_remove: Option<PathBuf> = None;

        if let Some(active) = active {
            active.abort_background().await;
            let _ = active.client.matrix_auth().logout().await;
            store_to_remove = Some(self.inner.store_dir(&active.store_id));
            drop(active);
            // Give aborted tasks a moment to release SQLite handles on Windows.
            tokio::time::sleep(Duration::from_millis(80)).await;
        }

        let _ = tokio::fs::remove_file(self.inner.session_path()).await;
        if let Some(store_dir) = store_to_remove {
            let _ = tokio::fs::remove_dir_all(store_dir).await;
        }

        self.inner.emit(CoreEvent::SessionChanged { session: None });
        Ok(())
    }
}

async fn build_client(homeserver: &str, store_dir: &Path) -> Result<Client, CoreError> {
    tokio::fs::create_dir_all(store_dir).await?;
    let client = Client::builder()
        .homeserver_url(homeserver)
        .sqlite_store(store_dir, Some(STORE_PASSPHRASE))
        .build()
        .await?;
    Ok(client)
}

fn normalize_homeserver(input: &str) -> Result<String, CoreError> {
    let trimmed = input.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Enter your homeserver URL, for example https://matrix.org".to_owned(),
        ));
    }
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err(CoreError::InvalidInput(
            "The homeserver must start with https:// or http://".to_owned(),
        ));
    }
    if trimmed.contains(char::is_whitespace) {
        return Err(CoreError::InvalidInput(
            "The homeserver URL must not contain spaces.".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

fn new_store_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    format!("store-{nanos}")
}

async fn save_session(inner: &Inner, stored: &StoredSession) -> Result<(), CoreError> {
    let path = inner.session_path();
    let json = serde_json::to_vec(stored)?;
    tokio::fs::write(&path, json).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = tokio::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).await;
    }
    Ok(())
}

/// Long-running sync loop. `sync_with_result_callback` calls back once per
/// successful sync response, which is when room list state is refreshed.
fn spawn_sync_loop(inner: Weak<Inner>, client: Client) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            if inner.upgrade().is_none() {
                break;
            }

            let callback_client = client.clone();
            let callback_inner = inner.clone();
            let result = client
                .sync_with_result_callback(SyncSettings::default(), move |sync_result| {
                    let client = callback_client.clone();
                    let inner = callback_inner.clone();
                    async move {
                        let Some(inner) = inner.upgrade() else {
                            return Ok(LoopCtrl::Break);
                        };
                        match sync_result {
                            Ok(_) => {
                                inner.emit(CoreEvent::SyncState {
                                    state: SyncPhase::Syncing,
                                    detail: None,
                                });
                                let rooms: Vec<RoomSummary> = collect_rooms(&client).await;
                                inner.emit(CoreEvent::RoomsUpdated { rooms });
                            }
                            Err(error) => {
                                inner.emit(CoreEvent::SyncState {
                                    state: SyncPhase::Error,
                                    detail: Some(error.to_string()),
                                });
                            }
                        }
                        Ok(LoopCtrl::Continue)
                    }
                })
                .await;

            let Some(inner) = inner.upgrade() else {
                break;
            };
            if let Err(error) = result {
                inner.emit(CoreEvent::SyncState {
                    state: SyncPhase::Error,
                    detail: Some(error.to_string()),
                });
            }
            tokio::time::sleep(Duration::from_secs(4)).await;
        }
    })
}

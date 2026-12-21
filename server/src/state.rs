use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use relay_proto::{ErrorBody, WsEvent};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};
use tokio::sync::broadcast;

use crate::util::{hash_token, now_ms};

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: String,
    pub data_dir: PathBuf,
    pub server_name: String,
    /// `open`, `invite` or `closed`.
    pub registration: String,
    pub invite_code: Option<String>,
    pub max_upload_bytes: usize,
    pub default_space: String,
}

impl Config {
    pub fn from_env() -> Self {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let registration = get("RELAY_REGISTRATION")
            .unwrap_or_else(|| "invite".to_owned())
            .to_ascii_lowercase();
        Self {
            bind: get("RELAY_BIND").unwrap_or_else(|| "0.0.0.0:8080".to_owned()),
            data_dir: PathBuf::from(get("RELAY_DATA_DIR").unwrap_or_else(|| "./data".to_owned())),
            server_name: get("RELAY_SERVER_NAME").unwrap_or_else(|| "Relay".to_owned()),
            registration: match registration.as_str() {
                "open" | "invite" | "closed" => registration,
                other => {
                    eprintln!("Unknown RELAY_REGISTRATION '{other}', using 'invite'.");
                    "invite".to_owned()
                }
            },
            invite_code: get("RELAY_INVITE_CODE"),
            max_upload_bytes: get("RELAY_MAX_UPLOAD_MB")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(25)
                .clamp(1, 512)
                * 1024
                * 1024,
            default_space: get("RELAY_DEFAULT_SPACE").unwrap_or_else(|| "Home".to_owned()),
        }
    }
}

pub struct Outbound {
    pub users: Vec<String>,
    pub event: WsEvent,
}

pub struct AppState {
    pub db: Mutex<Connection>,
    pub cfg: Config,
    pub invite_code: Mutex<Option<String>>,
    pub events: broadcast::Sender<Arc<Outbound>>,
    /// room id -> (user id -> last typing ping)
    pub typing: Mutex<HashMap<String, HashMap<String, Instant>>>,
    /// username -> (failed attempts, first failure)
    pub login_failures: Mutex<HashMap<String, (u32, Instant)>>,
}

impl AppState {
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        // A poisoned lock only means another request panicked; the data is fine.
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn publish(&self, users: Vec<String>, event: WsEvent) {
        if users.is_empty() {
            return;
        }
        let _ = self.events.send(Arc::new(Outbound { users, event }));
    }
}

pub type Shared = Arc<AppState>;

#[derive(Debug)]
pub enum ApiError {
    BadRequest(String),
    Unauthorized,
    BadLogin,
    Forbidden(String),
    NotFound,
    Conflict(String),
    TooManyRequests,
    Internal(String),
}

impl ApiError {
    pub fn bad(msg: impl Into<String>) -> Self {
        Self::BadRequest(msg.into())
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Internal(e.to_string())
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        Self::Internal(e.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, message) = match self {
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                "You are not signed in, or your session has ended.".to_owned(),
            ),
            Self::BadLogin => (
                StatusCode::UNAUTHORIZED,
                "Wrong username or password.".to_owned(),
            ),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, m),
            Self::NotFound => (StatusCode::NOT_FOUND, "Not found.".to_owned()),
            Self::Conflict(m) => (StatusCode::CONFLICT, m),
            Self::TooManyRequests => (
                StatusCode::TOO_MANY_REQUESTS,
                "Too many failed attempts. Try again in a few minutes.".to_owned(),
            ),
            Self::Internal(m) => {
                tracing::error!("internal error: {m}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "The server hit an unexpected error.".to_owned(),
                )
            }
        };
        (status, Json(ErrorBody { error: message })).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;

#[derive(Clone, Debug)]
pub struct Auth {
    pub user_id: String,
    pub device_id: String,
}

pub fn authenticate(state: &Shared, token: &str) -> ApiResult<Auth> {
    let conn = state.conn();
    let hash = hash_token(token);
    let found: Option<(String, String)> = conn
        .query_row(
            "SELECT user_id, device_id FROM sessions WHERE token_hash = ?1",
            params![hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (user_id, device_id) = found.ok_or(ApiError::Unauthorized)?;
    conn.execute(
        "UPDATE sessions SET last_seen_ms = ?1 WHERE token_hash = ?2",
        params![now_ms(), hash],
    )?;
    Ok(Auth { user_id, device_id })
}

impl FromRequestParts<Shared> for Auth {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Shared,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        authenticate(state, token.trim())
    }
}

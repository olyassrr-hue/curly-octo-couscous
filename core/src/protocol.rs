//! Supabase transport: anonymous auth (`/auth/v1`) and PostgREST (`/rest/v1`).
//!
//! Every call is plain HTTPS. The anon public key is safe in the app; the row
//! level security rules in `supabase/migrations` decide what a person can read.

use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    error::CoreError,
    model::{CreateRoomRequest, MemberSummary, Message, RoomSummary, SendState},
};

/// Connection details for one call.
#[derive(Clone, Debug)]
pub(crate) struct Conn {
    pub project_url: String,
    pub anon_key: String,
    pub access_token: String,
}

/// Tokens returned by Supabase auth.
#[derive(Clone, Debug)]
pub(crate) struct AuthTokens {
    pub access_token: String,
    pub refresh_token: String,
    pub user_id: Option<String>,
}

#[derive(Clone)]
pub(crate) struct Supabase {
    http: Client,
}

impl Supabase {
    pub fn new() -> Result<Self, CoreError> {
        let http = Client::builder()
            .user_agent("Relay/0.2")
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|error| CoreError::network(error.to_string()))?;
        Ok(Self { http })
    }

    // MARK: - Auth

    /// Makes one anonymous user for this device.
    pub async fn sign_in_anonymous(
        &self,
        project_url: &str,
        anon_key: &str,
    ) -> Result<AuthTokens, CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/signup"))
            .header("apikey", anon_key)
            .json(&json!({ "data": {} }));

        let value = self.execute(request, "sign in").await?;
        let parsed: AuthSession = serde_json::from_value(value)?;
        let access_token = parsed.access_token.unwrap_or_default();
        if access_token.is_empty() {
            return Err(CoreError::server(
                "Supabase did not return a token. Turn on anonymous sign-ins in Authentication, then try again.",
            ));
        }
        Ok(AuthTokens {
            access_token,
            refresh_token: parsed.refresh_token.unwrap_or_default(),
            user_id: parsed.user.map(|user| user.id),
        })
    }

    /// Swaps the refresh token for a fresh access token.
    pub async fn refresh(
        &self,
        project_url: &str,
        anon_key: &str,
        refresh_token: &str,
    ) -> Result<AuthTokens, CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/token"))
            .query(&[("grant_type", "refresh_token")])
            .header("apikey", anon_key)
            .json(&json!({ "refresh_token": refresh_token }));

        let value = self.execute(request, "refresh the token").await?;
        let parsed: AuthSession = serde_json::from_value(value)?;
        let access_token = parsed.access_token.unwrap_or_default();
        if access_token.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }
        Ok(AuthTokens {
            access_token,
            refresh_token: parsed.refresh_token.unwrap_or_default(),
            user_id: parsed.user.map(|user| user.id),
        })
    }

    // MARK: - Rows

    pub async fn upsert_profile(
        &self,
        conn: &Conn,
        user_id: &str,
        display_name: &str,
    ) -> Result<(), CoreError> {
        let request = self
            .authorize(
                self.http
                    .post(endpoint(&conn.project_url, "/rest/v1/profiles")),
                conn,
            )
            .header("Prefer", "resolution=merge-duplicates,return=minimal")
            .json(&json!({ "id": user_id, "display_name": display_name }));

        self.execute(request, "save your name").await?;
        Ok(())
    }

    pub async fn rooms(&self, conn: &Conn) -> Result<Vec<RoomSummary>, CoreError> {
        let request = self
            .authorize(
                self.http
                    .get(endpoint(&conn.project_url, "/rest/v1/my_rooms")),
                conn,
            )
            .query(&[("select", "*"), ("order", "last_activity.desc")]);

        let value = self.execute(request, "load rooms").await?;
        let rows: Vec<RoomRow> = serde_json::from_value(value)?;
        Ok(rows.into_iter().map(RoomRow::into_summary).collect())
    }

    pub async fn create_room(
        &self,
        conn: &Conn,
        request: &CreateRoomRequest,
    ) -> Result<String, CoreError> {
        let payload = json!({
            "p_name": request.name,
            "p_topic": request.topic,
            "p_is_private": request.is_private,
            "p_is_space": request.is_space,
        });
        let builder = self
            .authorize(
                self.http
                    .post(endpoint(&conn.project_url, "/rest/v1/rpc/create_room")),
                conn,
            )
            .json(&payload);

        let value = self.execute(builder, "create the room").await?;
        serde_json::from_value(value).map_err(CoreError::Serde)
    }

    pub async fn join_room(&self, conn: &Conn, code: &str) -> Result<String, CoreError> {
        let payload = json!({ "p_code": code });
        let builder = self
            .authorize(
                self.http
                    .post(endpoint(&conn.project_url, "/rest/v1/rpc/join_room")),
                conn,
            )
            .json(&payload);

        let value = self.execute(builder, "join the room").await?;
        serde_json::from_value(value).map_err(CoreError::Serde)
    }

    pub async fn messages(
        &self,
        conn: &Conn,
        room_id: &str,
        limit: u32,
    ) -> Result<Vec<Message>, CoreError> {
        let request = self
            .authorize(
                self.http
                    .get(endpoint(&conn.project_url, "/rest/v1/messages")),
                conn,
            )
            .query(&[
                ("select", "*".to_owned()),
                ("room_id", format!("eq.{room_id}")),
                ("order", "created_at.desc".to_owned()),
                ("limit", limit.to_string()),
            ]);

        let value = self.execute(request, "load messages").await?;
        let mut rows: Vec<MessageRow> = serde_json::from_value(value)?;
        rows.reverse();
        Ok(rows.into_iter().map(MessageRow::into_message).collect())
    }

    pub async fn send_message(
        &self,
        conn: &Conn,
        room_id: &str,
        author_id: &str,
        author_name: &str,
        body: &str,
        client_msg_id: &str,
    ) -> Result<Message, CoreError> {
        let payload = json!({
            "room_id": room_id,
            "author_id": author_id,
            "author_name": author_name,
            "body": body,
            "client_msg_id": client_msg_id,
        });
        let request = self
            .authorize(
                self.http
                    .post(endpoint(&conn.project_url, "/rest/v1/messages")),
                conn,
            )
            .header("Prefer", "return=representation")
            .json(&payload);

        let value = self.execute(request, "send the message").await?;
        let rows: Vec<MessageRow> = serde_json::from_value(value)?;
        rows.into_iter()
            .next()
            .map(MessageRow::into_message)
            .ok_or_else(|| CoreError::server("Supabase saved the message but did not return it."))
    }

    pub async fn members(
        &self,
        conn: &Conn,
        room_id: &str,
        own_id: &str,
    ) -> Result<Vec<MemberSummary>, CoreError> {
        let request = self
            .authorize(
                self.http
                    .get(endpoint(&conn.project_url, "/rest/v1/room_member_list")),
                conn,
            )
            .query(&[
                ("select", "*".to_owned()),
                ("room_id", format!("eq.{room_id}")),
            ]);

        let value = self.execute(request, "load members").await?;
        let rows: Vec<MemberRow> = serde_json::from_value(value)?;
        Ok(rows
            .into_iter()
            .map(|row| MemberSummary {
                is_own: row.user_id == own_id,
                user_id: row.user_id,
                display_name: row.display_name,
            })
            .collect())
    }

    // MARK: - Transport

    fn authorize(&self, builder: reqwest::RequestBuilder, conn: &Conn) -> reqwest::RequestBuilder {
        builder
            .header("apikey", &conn.anon_key)
            .header("Authorization", format!("Bearer {}", conn.access_token))
    }

    async fn execute(
        &self,
        request: reqwest::RequestBuilder,
        action: &str,
    ) -> Result<Value, CoreError> {
        let response = request
            .send()
            .await
            .map_err(|error| CoreError::network(format!("Could not {action}: {error}")))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| CoreError::network(error.to_string()))?;

        if status.as_u16() == 401 {
            return Err(CoreError::Unauthorized);
        }
        if status.is_success() {
            if text.trim().is_empty() {
                return Ok(Value::Null);
            }
            return serde_json::from_str(&text).map_err(|error| {
                CoreError::server(format!("Unexpected answer from Supabase: {error}"))
            });
        }
        Err(CoreError::server(format!(
            "Could not {action}: {}",
            describe(&text, status.as_u16())
        )))
    }
}

fn endpoint(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

fn describe(text: &str, status: u16) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        match value.get("error_code").and_then(Value::as_str) {
            Some("anonymous_provider_disabled") => {
                return "Anonymous sign-ins are off in this Supabase project. Open Authentication, then Sign In / Providers, turn on Anonymous sign-ins, tap Save, and try again.".to_owned()
            }
            _ => {}
        }
        match value.get("code").and_then(Value::as_str) {
            Some("PGRST205") => {
                return "The database tables are missing. Run supabase/migrations/20261220000000_init.sql in the Supabase SQL Editor, then try again.".to_owned()
            }
            _ => {}
        }
        for key in [
            "msg",
            "message",
            "error_description",
            "error",
            "hint",
            "details",
        ] {
            if let Some(found) = value.get(key).and_then(Value::as_str) {
                if !found.is_empty() {
                    return found.to_owned();
                }
            }
        }
    }
    let trimmed = text.trim();
    if trimmed.is_empty() {
        format!("Supabase answered with error {status}.")
    } else {
        trimmed.to_owned()
    }
}

// MARK: - Wire rows (column names as they are in Postgres)

#[derive(Debug, Deserialize)]
struct AuthSession {
    access_token: Option<String>,
    refresh_token: Option<String>,
    user: Option<AuthUser>,
}

#[derive(Debug, Deserialize)]
struct AuthUser {
    id: String,
}

#[derive(Debug, Deserialize)]
struct RoomRow {
    id: String,
    name: String,
    topic: Option<String>,
    is_private: bool,
    is_space: bool,
    invite_code: String,
    member_count: i64,
    last_message: Option<String>,
    last_activity: Option<String>,
}

impl RoomRow {
    fn into_summary(self) -> RoomSummary {
        RoomSummary {
            id: self.id,
            name: self.name,
            topic: self.topic,
            is_private: self.is_private,
            is_space: self.is_space,
            invite_code: self.invite_code,
            member_count: self.member_count,
            last_message: self.last_message,
            last_activity: self.last_activity,
        }
    }
}

#[derive(Debug, Deserialize)]
struct MessageRow {
    id: String,
    client_msg_id: String,
    room_id: String,
    author_id: String,
    author_name: String,
    body: String,
    created_at: String,
}

impl MessageRow {
    fn into_message(self) -> Message {
        Message {
            id: self.id,
            client_msg_id: self.client_msg_id,
            room_id: self.room_id,
            author_id: self.author_id,
            author_name: self.author_name,
            body: self.body,
            created_at: self.created_at,
            send_state: SendState::Sent,
        }
    }
}

#[derive(Debug, Deserialize)]
struct MemberRow {
    user_id: String,
    display_name: String,
}

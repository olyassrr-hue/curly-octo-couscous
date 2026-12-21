//! Supabase transport: email + password auth and Sign in with Apple
//! (`/auth/v1`), PostgREST (`/rest/v1`) and Storage (`/storage/v1`).
//!
//! Every call is plain HTTPS. The publishable key is safe in the app; the row
//! level security rules in `supabase/migrations` decide what a person can read.
//!
//! A person signs in with an email address and a password, or with Apple. The
//! Apple identity token goes to Supabase, which keeps the account.

use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    error::CoreError,
    model::{CreateRoomRequest, MemberSummary, Message, RoomSummary, SendState},
};

/// Bucket that holds pictures and voice notes.
pub(crate) const MEDIA_BUCKET: &str = "chat-media";

/// How long the link that goes into a new row stays valid, in seconds.
pub(crate) const MEDIA_LINK_SECONDS: u64 = 60 * 60 * 24 * 7;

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
    /// Name Supabase holds for the account, when it has one.
    pub display_name: Option<String>,
}

/// One outgoing message row.
pub(crate) struct Outgoing<'a> {
    pub body: &'a str,
    pub media_kind: &'a str,
    pub media_path: Option<&'a str>,
    pub media_duration_ms: Option<i32>,
    /// MIME type of the file, such as `image/jpeg`.
    pub media_type: Option<&'a str>,
    /// Name the file had on the phone.
    pub media_name: Option<&'a str>,
    /// A ready link to the file, when one was made.
    pub media_url: Option<&'a str>,
}

#[derive(Clone)]
pub(crate) struct Supabase {
    http: Client,
}

impl Supabase {
    pub fn new() -> Result<Self, CoreError> {
        let http = Client::builder()
            .user_agent("Relay/0.3")
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|error| CoreError::network(error.to_string()))?;
        Ok(Self { http })
    }

    // MARK: - Auth

    /// Signs in with an email address and a password.
    pub async fn sign_in_with_password(
        &self,
        project_url: &str,
        anon_key: &str,
        email: &str,
        password: &str,
    ) -> Result<AuthTokens, CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/token"))
            .query(&[("grant_type", "password")])
            .header("apikey", anon_key)
            .json(&json!({ "email": email, "password": password }));

        let value = self.execute_auth(request, "sign in").await?;
        parse_session(value)
    }

    /// Makes one account for an email address. When the project asks people to
    /// confirm by email, Supabase sends the link and returns no token.
    pub async fn sign_up_with_password(
        &self,
        project_url: &str,
        anon_key: &str,
        email: &str,
        password: &str,
        display_name: &str,
    ) -> Result<AuthTokens, CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/signup"))
            .header("apikey", anon_key)
            .json(&json!({
                "email": email,
                "password": password,
                "data": { "display_name": display_name },
            }));

        let value = self.execute_auth(request, "make your account").await?;
        parse_session(value)
    }

    /// Signs in with the identity token from Sign in with Apple. `nonce` is the
    /// raw value the token was made for; Supabase checks it.
    pub async fn sign_in_with_id_token(
        &self,
        project_url: &str,
        anon_key: &str,
        id_token: &str,
        nonce: &str,
    ) -> Result<AuthTokens, CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/token"))
            .query(&[("grant_type", "id_token")])
            .header("apikey", anon_key)
            .json(&json!({
                "provider": "apple",
                "id_token": id_token,
                "nonce": nonce,
            }));

        let value = self.execute_auth(request, "sign in with Apple").await?;
        parse_session(value)
    }

    /// Asks Supabase to mail a password-reset link to this address.
    pub async fn send_recovery(
        &self,
        project_url: &str,
        anon_key: &str,
        email: &str,
    ) -> Result<(), CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/recover"))
            .header("apikey", anon_key)
            .json(&json!({ "email": email }));

        self.execute_empty(request, "send the reset link").await
    }

    /// Swaps the token inside the reset link for a session.
    ///
    /// `token_hash` comes from the current mail template. `token` comes from the
    /// older one, and is also the 6-digit code some templates show.
    pub async fn verify_recovery(
        &self,
        project_url: &str,
        anon_key: &str,
        email: &str,
        token_hash: Option<&str>,
        token: Option<&str>,
    ) -> Result<AuthTokens, CoreError> {
        let request = self
            .http
            .post(endpoint(project_url, "/auth/v1/verify"))
            .header("apikey", anon_key);
        let request = match (token_hash, token) {
            (Some(hash), _) => request.json(&json!({ "type": "recovery", "token_hash": hash })),
            (None, Some(code))
                if code.len() == 6 && code.chars().all(|digit| digit.is_ascii_digit()) =>
            {
                request.json(&json!({ "type": "recovery", "email": email, "token": code }))
            }
            (None, Some(value)) => request.query(&[("type", "recovery"), ("token", value)]),
            (None, None) => return Err(CoreError::invalid("Paste the link from the email first.")),
        };

        let value = self.execute_auth(request, "check the reset link").await?;
        parse_session(value)
    }

    /// Sets a new password for the person the token belongs to.
    pub async fn update_password(
        &self,
        project_url: &str,
        anon_key: &str,
        access_token: &str,
        password: &str,
    ) -> Result<(), CoreError> {
        let request = self
            .http
            .put(endpoint(project_url, "/auth/v1/user"))
            .header("apikey", anon_key)
            .header("Authorization", format!("Bearer {access_token}"))
            .json(&json!({ "password": password }));

        self.execute_empty(request, "save the new password").await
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

        let value = self.execute_auth(request, "refresh the token").await?;
        let mut tokens = parse_session(value)?;
        if tokens.access_token.is_empty() {
            return Err(CoreError::NotAuthenticated);
        }
        tokens.user_id = tokens.user_id.take();
        Ok(tokens)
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
        // One odd row must not hide the rest of the room.
        let mut rows = read_rows(value);
        rows.reverse();
        Ok(rows.into_iter().map(MessageRow::into_message).collect())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_message(
        &self,
        conn: &Conn,
        room_id: &str,
        author_id: &str,
        author_name: &str,
        client_msg_id: &str,
        draft: &Outgoing<'_>,
    ) -> Result<Message, CoreError> {
        // Name, format and kind all go with the row, so another phone can draw
        // the file without guessing.
        let mut payload = json!({
            "room_id": room_id,
            "author_id": author_id,
            "author_name": author_name,
            "client_msg_id": client_msg_id,
            "body": draft.body,
            "media_kind": draft.media_kind,
            "media_path": draft.media_path,
            "media_duration_ms": draft.media_duration_ms,
        });
        let mut extra: Vec<&str> = Vec::new();
        if let Some(value) = draft.media_type {
            payload["media_type"] = json!(value);
            extra.push("media_type");
        }
        if let Some(value) = draft.media_name {
            payload["media_name"] = json!(value);
            extra.push("media_name");
        }
        if let Some(value) = draft.media_url {
            payload["media_url"] = json!(value);
            extra.push("media_url");
        }

        match self.post_row(conn, &payload).await {
            // A database made before the extra columns existed rejects them.
            // Post the same message without them rather than lose it.
            Err(error) if !extra.is_empty() && names_unknown_column(&error) => {
                if let Some(map) = payload.as_object_mut() {
                    for key in &extra {
                        map.remove(*key);
                    }
                }
                self.post_row(conn, &payload).await
            }
            other => other,
        }
    }

    /// Posts one message row and reads the saved row back.
    async fn post_row(&self, conn: &Conn, payload: &Value) -> Result<Message, CoreError> {
        let request = self
            .authorize(
                self.http
                    .post(endpoint(&conn.project_url, "/rest/v1/messages")),
                conn,
            )
            .header("Prefer", "return=representation")
            .json(payload);

        let value = self.execute(request, "send the message").await?;
        read_rows(value)
            .into_iter()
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

    // MARK: - Files

    /// Puts one file in the private bucket. `object_path` is the full path
    /// inside the bucket: `<user_id>/<room_id>/<random>.<ext>`.
    pub async fn upload_media(
        &self,
        conn: &Conn,
        object_path: &str,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<(), CoreError> {
        let request = self
            .authorize(
                self.http.post(endpoint(
                    &conn.project_url,
                    &format!("/storage/v1/object/{MEDIA_BUCKET}/{object_path}"),
                )),
                conn,
            )
            .header("Content-Type", content_type)
            .header("x-upsert", "false")
            .body(bytes);

        self.execute(request, "upload the file").await?;
        Ok(())
    }

    /// Makes a short-lived link for one stored file.
    pub async fn sign_media(
        &self,
        conn: &Conn,
        object_path: &str,
        expires_in: u64,
    ) -> Result<String, CoreError> {
        let request = self
            .authorize(
                self.http.post(endpoint(
                    &conn.project_url,
                    &format!("/storage/v1/object/sign/{MEDIA_BUCKET}/{object_path}"),
                )),
                conn,
            )
            .json(&json!({ "expiresIn": expires_in }));

        let value = self.execute(request, "open the file").await?;
        let signed = value
            .get("signedURL")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if signed.is_empty() {
            return Err(CoreError::server(
                "Supabase did not return a link to the file.",
            ));
        }
        Ok(format!(
            "{}/storage/v1{}",
            conn.project_url.trim_end_matches('/'),
            signed
        ))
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

    /// Runs a call that answers with no useful body.
    async fn execute_empty(
        &self,
        request: reqwest::RequestBuilder,
        action: &str,
    ) -> Result<(), CoreError> {
        let response = request
            .send()
            .await
            .map_err(|error| CoreError::network(format!("Could not {action}: {error}")))?;
        let status = response.status();
        if status.is_success() {
            return Ok(());
        }
        let text = response.text().await.unwrap_or_default();
        Err(auth_error(&text, status.as_u16()))
    }

    /// Like [`Self::execute`], but keeps the Supabase error code so the caller
    /// can tell a wrong password from a missing account.
    async fn execute_auth(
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

        if status.is_success() {
            return serde_json::from_str(&text).map_err(|error| {
                CoreError::server(format!("Unexpected answer from Supabase: {error}"))
            });
        }
        Err(auth_error(&text, status.as_u16()))
    }
}

fn endpoint(base: &str, path: &str) -> String {
    format!("{}{}", base.trim_end_matches('/'), path)
}

fn parse_session(value: Value) -> Result<AuthTokens, CoreError> {
    let parsed: AuthSession = serde_json::from_value(value)?;
    let display_name = parsed.user.as_ref().and_then(AuthUser::display_name);
    Ok(AuthTokens {
        access_token: parsed.access_token.unwrap_or_default(),
        refresh_token: parsed.refresh_token.unwrap_or_default(),
        user_id: parsed.user.map(|user| user.id),
        display_name,
    })
}

fn auth_error(text: &str, status: u16) -> CoreError {
    let code = serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|value| {
            value
                .get("error_code")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default();
    CoreError::Auth {
        code,
        message: describe(text, status),
    }
}

fn describe(text: &str, status: u16) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        match value.get("error_code").and_then(Value::as_str) {
            Some("anonymous_provider_disabled") => {
                return "Anonymous sign-ins are off in this Supabase project. Open Authentication, then Sign In / Providers, turn on Anonymous sign-ins, tap Save, and try again.".to_owned()
            }
            Some("email_address_invalid") => {
                return "Supabase rejected that email address. Type a real address, for example ada@example.com.".to_owned()
            }
            Some("otp_expired") => {
                return "That link is old or already used. Ask for a new link and try again.".to_owned()
            }
            Some("provider_disabled") | Some("oauth_provider_not_supported") => {
                return "Apple sign-in is off in this Supabase project. Open Authentication, then Sign In / Providers, turn on Apple, tap Save, and try again.".to_owned()
            }
            Some("over_email_send_rate_limit") | Some("over_request_rate_limit") => {
                return "Too many tries. Wait a minute, then try again.".to_owned()
            }
            Some("signup_disabled") => {
                return "This Supabase project does not allow new accounts. Open Authentication, then Sign In / Providers, and turn sign-ups on.".to_owned()
            }
            Some("weak_password") => {
                return "That password is too short. Use at least 6 characters.".to_owned()
            }
            _ => {}
        }
        match value.get("code").and_then(Value::as_str) {
            Some("PGRST205") => {
                return "The database tables are missing. Run the files in supabase/migrations in the Supabase SQL Editor, then try again.".to_owned()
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
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    user_metadata: Value,
}

impl AuthUser {
    /// Name Supabase holds for the account: what the app sent at sign-up, or
    /// the name Apple shared.
    fn display_name(&self) -> Option<String> {
        for key in ["display_name", "full_name", "name"] {
            if let Some(found) = self.user_metadata.get(key).and_then(Value::as_str) {
                let trimmed = found.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_owned());
                }
            }
        }
        self.email
            .as_deref()
            .and_then(|value| value.split('@').next())
            .map(str::to_owned)
            .filter(|value| !value.is_empty())
    }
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

/// One row of the `messages` table. Every field is optional on purpose: a row
/// from an older database, or one odd value, must not drop the whole room.
#[derive(Debug, Default, Deserialize)]
struct MessageRow {
    #[serde(default)]
    id: String,
    #[serde(default)]
    client_msg_id: String,
    #[serde(default)]
    room_id: String,
    #[serde(default)]
    author_id: String,
    #[serde(default)]
    author_name: String,
    /// Words. A file-only row leaves this `EMPTY`, and an old row may hold
    /// null, so the text is optional.
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    media_kind: Option<String>,
    #[serde(default)]
    media_path: Option<String>,
    #[serde(default, deserialize_with = "optional_i32")]
    media_duration_ms: Option<i32>,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    media_name: Option<String>,
    #[serde(default)]
    media_url: Option<String>,
}

impl MessageRow {
    fn into_message(self) -> Message {
        let client_msg_id = if self.client_msg_id.trim().is_empty() {
            self.id.clone()
        } else {
            self.client_msg_id
        };
        Message {
            id: self.id,
            client_msg_id,
            room_id: self.room_id,
            author_id: self.author_id,
            author_name: if self.author_name.trim().is_empty() {
                "Someone".to_owned()
            } else {
                self.author_name
            },
            body: self.body.unwrap_or_default(),
            created_at: self.created_at,
            send_state: SendState::Sent,
            media_kind: self
                .media_kind
                .map(|value| value.trim().to_lowercase())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "text".to_owned()),
            media_path: self.media_path.filter(|value| !value.trim().is_empty()),
            media_duration_ms: self.media_duration_ms,
            media_type: self.media_type.filter(|value| !value.trim().is_empty()),
            media_name: self.media_name.filter(|value| !value.trim().is_empty()),
            media_url: self.media_url.filter(|value| !value.trim().is_empty()),
        }
    }
}

/// Reads the rows Supabase answered with. A row that cannot be read is
/// skipped, so one bad row never blanks the room.
fn read_rows(value: Value) -> Vec<MessageRow> {
    let list = match value {
        Value::Array(items) => items,
        Value::Null => Vec::new(),
        other => vec![other],
    };
    list.into_iter()
        .filter_map(|row| match serde_json::from_value::<MessageRow>(row) {
            Ok(row) => Some(row),
            Err(error) => {
                // Say why a row was skipped, so the cause can be found.
                eprintln!("relay: skipped a message row: {error}");
                None
            }
        })
        .filter(|row| !row.id.trim().is_empty())
        .collect()
}

/// Reads a length in milliseconds. It may arrive as a number, a string or
/// null, so a row with an odd value is still read.
fn optional_i32<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let number = match value {
        Some(Value::Number(number)) => number.as_i64(),
        Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    Ok(number.map(|value| value.clamp(0, i64::from(i32::MAX)) as i32))
}

/// True when Supabase refused a column the table does not have.
fn names_unknown_column(error: &CoreError) -> bool {
    let text = error.to_string().to_lowercase();
    (text.contains("media_type")
        || text.contains("media_name")
        || text.contains("media_url")
        || text.contains("pgrst204"))
        && (text.contains("column") || text.contains("schema"))
}

#[derive(Debug, Deserialize)]
struct MemberRow {
    user_id: String,
    display_name: String,
}

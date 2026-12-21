use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use relay_proto::*;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use std::time::Instant;

use crate::{
    db,
    state::{ApiError, ApiResult, Auth, Shared},
    util::*,
};

const MAX_BODY_CHARS: usize = 8000;
const PAGE_DEFAULT: usize = 40;
const PAGE_MAX: usize = 100;

// ---------------------------------------------------------------- helpers

fn valid_username(name: &str) -> bool {
    (3..=32).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

fn clean_name(name: &str, what: &str, max: usize) -> ApiResult<String> {
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err(ApiError::bad(format!("The {what} cannot be empty.")));
    }
    if name.chars().count() > max {
        return Err(ApiError::bad(format!(
            "The {what} is too long (max {max} characters)."
        )));
    }
    Ok(name)
}

fn add_member(conn: &Connection, room_id: &str, user_id: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO members (room_id, user_id, last_read_seq, joined_ms) \
         VALUES (?1, ?2, COALESCE((SELECT MAX(seq) FROM messages WHERE room_id = ?1), 0), ?3)",
        params![room_id, user_id, now_ms()],
    )?;
    Ok(())
}

#[allow(dead_code)]
struct RoomRow {
    id: String,
    name: String,
    topic: Option<String>,
    is_space: bool,
    is_direct: bool,
    is_public: bool,
    parent_id: Option<String>,
    owner_id: Option<String>,
}

fn room_row(conn: &Connection, id: &str) -> ApiResult<RoomRow> {
    conn.query_row(
        "SELECT id, name, topic, is_space, is_direct, is_public, parent_id, owner_id FROM rooms WHERE id = ?1",
        params![id],
        |r| {
            Ok(RoomRow {
                id: r.get(0)?,
                name: r.get(1)?,
                topic: r.get(2)?,
                is_space: r.get::<_, i64>(3)? != 0,
                is_direct: r.get::<_, i64>(4)? != 0,
                is_public: r.get::<_, i64>(5)? != 0,
                parent_id: r.get(6)?,
                owner_id: r.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or(ApiError::NotFound)
}

/// 404 for non-members as well, so room ids do not leak.
fn require_member(conn: &Connection, room_id: &str, user_id: &str) -> ApiResult<RoomRow> {
    let room = room_row(conn, room_id)?;
    if !db::is_member(conn, room_id, user_id)? {
        return Err(ApiError::NotFound);
    }
    Ok(room)
}

fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn summaries(conn: &Connection, user_id: &str) -> rusqlite::Result<Vec<RoomSummary>> {
    let mut stmt = conn.prepare(
        "SELECT r.id, r.name, r.topic, r.is_space, r.is_direct, r.parent_id, m.last_read_seq, \
                (SELECT COUNT(*) FROM members x WHERE x.room_id = r.id) \
         FROM rooms r JOIN members m ON m.room_id = r.id AND m.user_id = ?1 \
         ORDER BY r.created_ms ASC",
    )?;
    let rows: Vec<(
        String,
        String,
        Option<String>,
        bool,
        bool,
        Option<String>,
        i64,
        i64,
    )> = stmt
        .query_map(params![user_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, i64>(3)? != 0,
                r.get::<_, i64>(4)? != 0,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?
        .collect::<Result<_, _>>()?;

    let mention_pattern = format!("%@{}%", like_escape(user_id));
    let mut out = Vec::with_capacity(rows.len());
    for (id, name, topic, is_space, is_direct, parent_id, last_read, member_count) in rows {
        let (mut unread, mut mentions, mut last_message, mut last_ts) = (0u64, 0u64, None, None);
        let mut display = name;
        if !is_space {
            unread = conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE room_id = ?1 AND seq > ?2 AND sender_id != ?3 AND deleted = 0",
                params![id, last_read, user_id],
                |r| r.get::<_, i64>(0),
            )? as u64;
            mentions = conn.query_row(
                "SELECT COUNT(*) FROM messages WHERE room_id = ?1 AND seq > ?2 AND sender_id != ?3 \
                 AND deleted = 0 AND lower(body) LIKE ?4 ESCAPE '\\'",
                params![id, last_read, user_id, mention_pattern],
                |r| r.get::<_, i64>(0),
            )? as u64;
            if let Some((body, ts, deleted)) = conn
                .query_row(
                    "SELECT body, created_ms, deleted FROM messages WHERE room_id = ?1 ORDER BY seq DESC LIMIT 1",
                    params![id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)? != 0)),
                )
                .optional()?
            {
                last_message = Some(if deleted {
                    "Message deleted".to_owned()
                } else {
                    body.chars().take(120).collect()
                });
                last_ts = Some(ts.max(0) as u64);
            }
            if is_direct {
                if let Some(other) = conn
                    .query_row(
                        "SELECT u.display_name FROM members m JOIN users u ON u.id = m.user_id \
                         WHERE m.room_id = ?1 AND m.user_id != ?2 LIMIT 1",
                        params![id, user_id],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?
                {
                    display = other;
                }
            }
        }
        out.push(RoomSummary {
            id,
            name: display,
            topic,
            avatar_url: None,
            is_space,
            is_direct,
            is_encrypted: false,
            unread,
            mentions,
            members: member_count.max(0) as u64,
            last_message,
            last_activity_ts: last_ts,
            parent_space_ids: parent_id.into_iter().collect(),
        });
    }
    Ok(out)
}

fn members_of(conn: &Connection, room_id: &str) -> rusqlite::Result<Vec<Member>> {
    let mut stmt = conn.prepare(
        "SELECT u.id, u.display_name FROM members m JOIN users u ON u.id = m.user_id \
         WHERE m.room_id = ?1 ORDER BY lower(u.display_name)",
    )?;
    let rows = stmt.query_map(params![room_id], |r| {
        Ok(Member {
            user_id: r.get(0)?,
            display_name: r.get(1)?,
            avatar_url: None,
        })
    })?;
    rows.collect()
}

pub fn typing_users(state: &Shared, conn: &Connection, room_id: &str) -> Vec<Member> {
    let ids: Vec<String> = {
        let typing = state.typing.lock().unwrap_or_else(|e| e.into_inner());
        typing
            .get(room_id)
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default()
    };
    ids.into_iter()
        .filter_map(|id| {
            db::display_name(conn, &id)
                .ok()
                .flatten()
                .map(|display_name| Member {
                    user_id: id,
                    display_name,
                    avatar_url: None,
                })
        })
        .collect()
}

fn notify_rooms_changed(state: &Shared, users: Vec<String>) {
    state.publish(users, WsEvent::RoomsChanged);
}

/// Creates a user and joins them to every `auto_join` room. Used by the
/// register endpoint and by the `create-user` command.
pub fn create_user_record(
    state: &Shared,
    username: &str,
    password: &str,
    display_name: Option<&str>,
) -> ApiResult<String> {
    if !valid_username(username) {
        return Err(ApiError::bad(
            "Usernames are 3-32 characters: lowercase letters, digits, '.', '_' or '-'.",
        ));
    }
    if password.chars().count() < 8 {
        return Err(ApiError::bad("Use a password with at least 8 characters."));
    }
    if password.len() > 256 {
        return Err(ApiError::bad("That password is too long."));
    }
    let display = match display_name.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => clean_name(d, "display name", 48)?,
        None => username.to_owned(),
    };
    let hash = hash_password(password);
    let mut affected: Vec<String> = Vec::new();
    {
        let mut conn = state.conn();
        let tx = conn.transaction()?;
        let inserted = tx.execute(
            "INSERT OR IGNORE INTO users (id, display_name, password_hash, created_ms) VALUES (?1, ?2, ?3, ?4)",
            params![username, display, hash, now_ms()],
        )?;
        if inserted == 0 {
            return Err(ApiError::Conflict(
                "That username is already taken.".to_owned(),
            ));
        }
        let auto: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM rooms WHERE auto_join = 1")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for room in &auto {
            affected.extend(db::member_ids(&tx, room)?);
            add_member(&tx, room, username)?;
        }
        tx.commit()?;
    }
    affected.sort();
    affected.dedup();
    notify_rooms_changed(state, affected);
    Ok(username.to_owned())
}

fn open_session(
    state: &Shared,
    user_id: &str,
    device_name: Option<&str>,
) -> ApiResult<AuthResponse> {
    let token = random_hex(32);
    let device_id = random_hex(6).to_ascii_uppercase();
    let device_name: Option<String> =
        device_name.map(|d| d.chars().filter(|c| !c.is_control()).take(80).collect());
    let conn = state.conn();
    conn.execute(
        "INSERT INTO sessions (token_hash, user_id, device_id, device_name, created_ms, last_seen_ms) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![hash_token(&token), user_id, device_id, device_name, now_ms()],
    )?;
    let display_name = db::display_name(&conn, user_id)?;
    Ok(AuthResponse {
        token,
        device_id,
        user: UserInfo {
            user_id: user_id.to_owned(),
            display_name,
        },
    })
}

// ---------------------------------------------------------------- public

pub async fn health() -> &'static str {
    "ok"
}

pub async fn info(State(state): State<Shared>) -> Json<ServerInfo> {
    Json(ServerInfo {
        name: state.cfg.server_name.clone(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        registration: state.cfg.registration.clone(),
        max_upload_bytes: state.cfg.max_upload_bytes as u64,
    })
}

pub async fn register(
    State(state): State<Shared>,
    Json(req): Json<RegisterRequest>,
) -> ApiResult<Json<AuthResponse>> {
    match state.cfg.registration.as_str() {
        "closed" => {
            return Err(ApiError::Forbidden(
                "This server is not accepting new accounts. Ask the owner to create one for you."
                    .to_owned(),
            ))
        }
        "invite" => {
            let expected = state
                .invite_code
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .unwrap_or_default();
            let given = req.invite_code.as_deref().unwrap_or("").trim().to_owned();
            if expected.is_empty() || !constant_time_eq(&given, &expected) {
                return Err(ApiError::Forbidden(
                    "That invite code is not valid.".to_owned(),
                ));
            }
        }
        _ => {}
    }
    let username = req.username.trim().to_ascii_lowercase();
    let password = req.password.clone();
    let display = req.display_name.clone();
    // Hashing is CPU heavy: keep it off the async workers.
    let st = state.clone();
    let user = tokio::task::spawn_blocking(move || {
        create_user_record(&st, &username, &password, display.as_deref())
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))??;
    Ok(Json(open_session(
        &state,
        &user,
        req.device_name.as_deref(),
    )?))
}

pub async fn login(
    State(state): State<Shared>,
    Json(req): Json<LoginRequest>,
) -> ApiResult<Json<AuthResponse>> {
    let username = req.username.trim().to_ascii_lowercase();
    {
        let mut failures = state
            .login_failures
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some((count, since)) = failures.get(&username).copied() {
            if since.elapsed().as_secs() > 600 {
                failures.remove(&username);
            } else if count >= 8 {
                return Err(ApiError::TooManyRequests);
            }
        }
    }
    let stored: Option<String> = {
        let conn = state.conn();
        conn.query_row(
            "SELECT password_hash FROM users WHERE id = ?1",
            params![username],
            |r| r.get(0),
        )
        .optional()?
    };
    let password = req.password.clone();
    let ok = tokio::task::spawn_blocking(move || match stored {
        Some(hash) => verify_password(&password, &hash),
        None => {
            // Spend comparable time so unknown names are not detectable by timing.
            let _ = hash_password(&password);
            false
        }
    })
    .await
    .map_err(|e| ApiError::Internal(e.to_string()))?;
    if !ok {
        let mut failures = state
            .login_failures
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let entry = failures.entry(username).or_insert((0, Instant::now()));
        entry.0 += 1;
        return Err(ApiError::BadLogin);
    }
    state
        .login_failures
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&username);
    Ok(Json(open_session(
        &state,
        &username,
        req.device_name.as_deref(),
    )?))
}

// ------------------------------------------------------------- account

pub async fn logout(State(state): State<Shared>, auth: Auth) -> ApiResult<StatusCode> {
    let conn = state.conn();
    conn.execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND device_id = ?2",
        params![auth.user_id, auth.device_id],
    )?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn me(State(state): State<Shared>, auth: Auth) -> ApiResult<Json<UserInfo>> {
    let conn = state.conn();
    let display_name = db::display_name(&conn, &auth.user_id)?;
    Ok(Json(UserInfo {
        user_id: auth.user_id,
        display_name,
    }))
}

pub async fn find_user(
    State(state): State<Shared>,
    _auth: Auth,
    Path(username): Path<String>,
) -> ApiResult<Json<UserInfo>> {
    let username = username.trim().trim_start_matches('@').to_ascii_lowercase();
    let conn = state.conn();
    let display_name = db::display_name(&conn, &username)?.ok_or(ApiError::NotFound)?;
    Ok(Json(UserInfo {
        user_id: username,
        display_name: Some(display_name),
    }))
}

// --------------------------------------------------------------- rooms

pub async fn list_rooms(
    State(state): State<Shared>,
    auth: Auth,
) -> ApiResult<Json<Vec<RoomSummary>>> {
    let conn = state.conn();
    Ok(Json(summaries(&conn, &auth.user_id)?))
}

pub async fn create_space(
    State(state): State<Shared>,
    auth: Auth,
    Json(req): Json<CreateSpaceRequest>,
) -> ApiResult<Json<IdResponse>> {
    let name = clean_name(&req.name, "space name", 48)?;
    let space_id = new_id("space");
    {
        let mut conn = state.conn();
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO rooms (id, name, is_space, is_public, owner_id, created_ms) VALUES (?1, ?2, 1, ?3, ?4, ?5)",
            params![space_id, name, req.public as i64, auth.user_id, now_ms()],
        )?;
        add_member(&tx, &space_id, &auth.user_id)?;
        let general = new_id("room");
        tx.execute(
            "INSERT INTO rooms (id, name, parent_id, is_public, owner_id, created_ms) VALUES (?1, 'general', ?2, ?3, ?4, ?5)",
            params![general, space_id, req.public as i64, auth.user_id, now_ms() + 1],
        )?;
        add_member(&tx, &general, &auth.user_id)?;
        tx.commit()?;
    }
    notify_rooms_changed(&state, vec![auth.user_id]);
    Ok(Json(IdResponse { id: space_id }))
}

pub async fn create_room(
    State(state): State<Shared>,
    auth: Auth,
    Json(req): Json<CreateRoomRequest>,
) -> ApiResult<Json<IdResponse>> {
    let name = clean_name(&req.name, "room name", 48)?;
    let topic = match req
        .topic
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        Some(t) => Some(clean_name(t, "topic", 200)?),
        None => None,
    };
    let room_id = new_id("room");
    let recipients;
    {
        let mut conn = state.conn();
        let tx = conn.transaction()?;
        let mut parent: Option<String> = None;
        let mut space_members: Vec<String> = Vec::new();
        if let Some(space_id) = req.space_id.as_deref() {
            let space = room_row(&tx, space_id)?;
            if !space.is_space || !db::is_member(&tx, space_id, &auth.user_id)? {
                return Err(ApiError::NotFound);
            }
            if space.owner_id.as_deref() != Some(auth.user_id.as_str()) {
                return Err(ApiError::Forbidden(
                    "Only the owner of a space can add rooms to it.".to_owned(),
                ));
            }
            space_members = db::member_ids(&tx, space_id)?;
            parent = Some(space_id.to_owned());
        }
        tx.execute(
            "INSERT INTO rooms (id, name, topic, is_public, parent_id, owner_id, created_ms) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                room_id,
                name,
                topic,
                req.public as i64,
                parent,
                auth.user_id,
                now_ms()
            ],
        )?;
        add_member(&tx, &room_id, &auth.user_id)?;
        let mut users = vec![auth.user_id.clone()];
        if req.public {
            for member in space_members {
                add_member(&tx, &room_id, &member)?;
                users.push(member);
            }
        }
        users.sort();
        users.dedup();
        recipients = users;
        tx.commit()?;
    }
    notify_rooms_changed(&state, recipients);
    Ok(Json(IdResponse { id: room_id }))
}

pub async fn start_direct(
    State(state): State<Shared>,
    auth: Auth,
    Json(req): Json<DirectRequest>,
) -> ApiResult<Json<IdResponse>> {
    let other = req
        .user_id
        .trim()
        .trim_start_matches('@')
        .to_ascii_lowercase();
    if other == auth.user_id {
        return Err(ApiError::bad("You cannot message yourself."));
    }
    let existing;
    let room_id;
    {
        let mut conn = state.conn();
        if db::display_name(&conn, &other)?.is_none() {
            return Err(ApiError::bad(
                "There is no user with that name on this server.",
            ));
        }
        existing = conn
            .query_row(
                "SELECT r.id FROM rooms r \
                 JOIN members a ON a.room_id = r.id AND a.user_id = ?1 \
                 JOIN members b ON b.room_id = r.id AND b.user_id = ?2 \
                 WHERE r.is_direct = 1 LIMIT 1",
                params![auth.user_id, other],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        room_id = match &existing {
            Some(id) => id.clone(),
            None => {
                let id = new_id("dm");
                let tx = conn.transaction()?;
                tx.execute(
                    "INSERT INTO rooms (id, name, is_direct, owner_id, created_ms) VALUES (?1, 'Direct message', 1, ?2, ?3)",
                    params![id, auth.user_id, now_ms()],
                )?;
                add_member(&tx, &id, &auth.user_id)?;
                add_member(&tx, &id, &other)?;
                tx.commit()?;
                id
            }
        };
    }
    if existing.is_none() {
        notify_rooms_changed(&state, vec![auth.user_id, other]);
    }
    Ok(Json(IdResponse { id: room_id }))
}

pub async fn discover(
    State(state): State<Shared>,
    auth: Auth,
) -> ApiResult<Json<Vec<RoomSummary>>> {
    let conn = state.conn();
    let mut stmt = conn.prepare(
        "SELECT r.id, r.name, r.topic, r.is_space, r.parent_id, \
                (SELECT COUNT(*) FROM members x WHERE x.room_id = r.id) \
         FROM rooms r \
         WHERE r.is_public = 1 AND r.is_direct = 0 \
           AND NOT EXISTS (SELECT 1 FROM members m WHERE m.room_id = r.id AND m.user_id = ?1) \
         ORDER BY r.is_space DESC, r.name ASC LIMIT 200",
    )?;
    let rows = stmt.query_map(params![auth.user_id], |r| {
        Ok(RoomSummary {
            id: r.get(0)?,
            name: r.get(1)?,
            topic: r.get(2)?,
            avatar_url: None,
            is_space: r.get::<_, i64>(3)? != 0,
            is_direct: false,
            is_encrypted: false,
            unread: 0,
            mentions: 0,
            members: r.get::<_, i64>(5)?.max(0) as u64,
            last_message: None,
            last_activity_ts: None,
            parent_space_ids: r.get::<_, Option<String>>(4)?.into_iter().collect(),
        })
    })?;
    Ok(Json(rows.collect::<Result<_, _>>()?))
}

pub async fn join_room(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut audience;
    {
        let mut conn = state.conn();
        let room = room_row(&conn, &room_id)?;
        if room.is_direct || !room.is_public {
            return Err(ApiError::NotFound);
        }
        audience = db::member_ids(&conn, &room_id)?;
        let tx = conn.transaction()?;
        add_member(&tx, &room_id, &auth.user_id)?;
        if room.is_space {
            let children: Vec<String> = {
                let mut stmt =
                    tx.prepare("SELECT id FROM rooms WHERE parent_id = ?1 AND is_public = 1")?;
                let rows = stmt.query_map(params![room_id], |r| r.get::<_, String>(0))?;
                rows.collect::<Result<_, _>>()?
            };
            for child in children {
                audience.extend(db::member_ids(&tx, &child)?);
                add_member(&tx, &child, &auth.user_id)?;
            }
        } else if let Some(parent) = room.parent_id.as_deref() {
            audience.extend(db::member_ids(&tx, parent)?);
            add_member(&tx, parent, &auth.user_id)?;
        }
        tx.commit()?;
    }
    audience.push(auth.user_id);
    audience.sort();
    audience.dedup();
    notify_rooms_changed(&state, audience);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn leave_room(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
) -> ApiResult<StatusCode> {
    let mut audience;
    {
        let mut conn = state.conn();
        let room = require_member(&conn, &room_id, &auth.user_id)?;
        if room.is_direct {
            return Err(ApiError::bad("Direct messages cannot be left."));
        }
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM members WHERE room_id = ?1 AND user_id = ?2",
            params![room_id, auth.user_id],
        )?;
        if room.is_space {
            tx.execute(
                "DELETE FROM members WHERE user_id = ?2 AND room_id IN (SELECT id FROM rooms WHERE parent_id = ?1)",
                params![room_id, auth.user_id],
            )?;
        }
        audience = db::member_ids(&tx, &room_id)?;
        tx.commit()?;
    }
    audience.push(auth.user_id);
    notify_rooms_changed(&state, audience);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_members(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
) -> ApiResult<Json<Vec<Member>>> {
    let conn = state.conn();
    require_member(&conn, &room_id, &auth.user_id)?;
    Ok(Json(members_of(&conn, &room_id)?))
}

pub async fn invite(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
    Json(req): Json<InviteRequest>,
) -> ApiResult<StatusCode> {
    let target = req
        .user_id
        .trim()
        .trim_start_matches('@')
        .to_ascii_lowercase();
    let mut audience;
    {
        let mut conn = state.conn();
        let room = require_member(&conn, &room_id, &auth.user_id)?;
        if room.is_direct {
            return Err(ApiError::bad("You cannot add people to a direct message."));
        }
        if db::display_name(&conn, &target)?.is_none() {
            return Err(ApiError::bad(
                "There is no user with that name on this server.",
            ));
        }
        audience = db::member_ids(&conn, &room_id)?;
        let tx = conn.transaction()?;
        add_member(&tx, &room_id, &target)?;
        if let Some(parent) = room.parent_id.as_deref() {
            add_member(&tx, parent, &target)?;
        }
        tx.commit()?;
    }
    audience.push(target);
    audience.sort();
    audience.dedup();
    notify_rooms_changed(&state, audience);
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------ messages

#[derive(Deserialize)]
pub struct PageQuery {
    before: Option<i64>,
    limit: Option<usize>,
}

pub async fn list_messages(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
    Query(q): Query<PageQuery>,
) -> ApiResult<Json<MessagesPage>> {
    let conn = state.conn();
    let room = require_member(&conn, &room_id, &auth.user_id)?;
    if room.is_space {
        return Ok(Json(MessagesPage {
            messages: vec![],
            has_more: false,
        }));
    }
    let limit = q.limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let (messages, has_more) = db::load_page(&conn, &room_id, q.before, limit)?;
    Ok(Json(MessagesPage { messages, has_more }))
}

fn insert_message(
    state: &Shared,
    auth: &Auth,
    room_id: &str,
    body: &str,
    is_emote: bool,
    reply_to: Option<&str>,
    attachment: Option<(&str, &str, &str, usize, AttachmentKind)>,
    client_txn: Option<String>,
) -> ApiResult<WireMessage> {
    let (mut message, audience) =
        {
            let conn = state.conn();
            let room = require_member(&conn, room_id, &auth.user_id)?;
            if room.is_space {
                return Err(ApiError::bad(
                    "Spaces do not have messages. Pick a room inside it.",
                ));
            }
            if let Some(reply) = reply_to {
                let same_room: bool = conn
                    .query_row(
                        "SELECT 1 FROM messages WHERE id = ?1 AND room_id = ?2",
                        params![reply, room_id],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_some();
                if !same_room {
                    return Err(ApiError::bad(
                        "The message you are replying to no longer exists.",
                    ));
                }
            }
            let id = new_id("m");
            let (att_id, att_name, att_mime, att_size, att_kind) = match attachment {
                Some((aid, name, mime, size, kind)) => (
                    Some(aid.to_owned()),
                    Some(name.to_owned()),
                    Some(mime.to_owned()),
                    Some(size as i64),
                    Some(kind.as_str().to_owned()),
                ),
                None => (None, None, None, None, None),
            };
            conn.execute(
            "INSERT INTO messages (id, room_id, sender_id, body, is_emote, reply_to, created_ms, \
                                   att_id, att_filename, att_mime, att_size, att_kind) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id, room_id, auth.user_id, body, is_emote as i64, reply_to, now_ms(),
                att_id, att_name, att_mime, att_size, att_kind
            ],
        )?;
            // Sending counts as reading everything up to your own message.
            conn.execute(
            "UPDATE members SET last_read_seq = (SELECT MAX(seq) FROM messages WHERE room_id = ?1) \
             WHERE room_id = ?1 AND user_id = ?2",
            params![room_id, auth.user_id],
        )?;
            let message = db::load_message(&conn, &id)?.ok_or(ApiError::NotFound)?;
            (message, db::member_ids(&conn, room_id)?)
        };
    message.client_txn = client_txn;

    // The sender stopped typing the moment the message landed.
    let typing_changed = {
        let mut typing = state.typing.lock().unwrap_or_else(|e| e.into_inner());
        typing
            .get_mut(room_id)
            .map(|m| m.remove(&auth.user_id).is_some())
            .unwrap_or(false)
    };
    state.publish(
        audience.clone(),
        WsEvent::Message {
            room_id: room_id.to_owned(),
            message: message.clone(),
        },
    );
    if typing_changed {
        let users = typing_users(state, &state.conn(), room_id);
        state.publish(
            audience.clone(),
            WsEvent::Typing {
                room_id: room_id.to_owned(),
                users,
            },
        );
    }
    notify_rooms_changed(state, audience);
    Ok(message)
}

pub async fn send_message(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
    Json(req): Json<SendMessageRequest>,
) -> ApiResult<Json<WireMessage>> {
    let body = req.body.trim();
    if body.is_empty() {
        return Err(ApiError::bad("Write something before sending."));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError::bad(format!(
            "That message is too long (max {MAX_BODY_CHARS} characters)."
        )));
    }
    let message = insert_message(
        &state,
        &auth,
        &room_id,
        body,
        req.is_emote,
        req.reply_to.as_deref(),
        None,
        req.client_txn,
    )?;
    Ok(Json(message))
}

pub async fn edit_message(
    State(state): State<Shared>,
    auth: Auth,
    Path((room_id, message_id)): Path<(String, String)>,
    Json(req): Json<EditMessageRequest>,
) -> ApiResult<Json<WireMessage>> {
    let body = req.body.trim();
    if body.is_empty() {
        return Err(ApiError::bad("A message cannot be empty."));
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(ApiError::bad(format!(
            "That message is too long (max {MAX_BODY_CHARS} characters)."
        )));
    }
    let (message, audience) = {
        let conn = state.conn();
        require_member(&conn, &room_id, &auth.user_id)?;
        let sender: Option<(String, i64)> = conn
            .query_row(
                "SELECT sender_id, deleted FROM messages WHERE id = ?1 AND room_id = ?2",
                params![message_id, room_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match sender {
            None => return Err(ApiError::NotFound),
            Some((s, _)) if s != auth.user_id => {
                return Err(ApiError::Forbidden(
                    "You can only edit your own messages.".to_owned(),
                ))
            }
            Some((_, deleted)) if deleted != 0 => {
                return Err(ApiError::bad("That message was deleted."))
            }
            _ => {}
        }
        conn.execute(
            "UPDATE messages SET body = ?1, edited_ms = ?2 WHERE id = ?3",
            params![body, now_ms(), message_id],
        )?;
        (
            db::load_message(&conn, &message_id)?.ok_or(ApiError::NotFound)?,
            db::member_ids(&conn, &room_id)?,
        )
    };
    state.publish(
        audience.clone(),
        WsEvent::MessageUpdated {
            room_id,
            message: message.clone(),
        },
    );
    notify_rooms_changed(&state, audience);
    Ok(Json(message))
}

pub async fn delete_message(
    State(state): State<Shared>,
    auth: Auth,
    Path((room_id, message_id)): Path<(String, String)>,
) -> ApiResult<StatusCode> {
    let (message, audience) = {
        let conn = state.conn();
        let room = require_member(&conn, &room_id, &auth.user_id)?;
        let sender: String = conn
            .query_row(
                "SELECT sender_id FROM messages WHERE id = ?1 AND room_id = ?2",
                params![message_id, room_id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(ApiError::NotFound)?;
        if sender != auth.user_id && room.owner_id.as_deref() != Some(auth.user_id.as_str()) {
            return Err(ApiError::Forbidden(
                "You can only delete your own messages.".to_owned(),
            ));
        }
        conn.execute(
            "UPDATE messages SET deleted = 1 WHERE id = ?1",
            params![message_id],
        )?;
        (
            db::load_message(&conn, &message_id)?.ok_or(ApiError::NotFound)?,
            db::member_ids(&conn, &room_id)?,
        )
    };
    state.publish(
        audience.clone(),
        WsEvent::MessageUpdated { room_id, message },
    );
    notify_rooms_changed(&state, audience);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn set_typing(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
    Json(req): Json<TypingRequest>,
) -> ApiResult<StatusCode> {
    let audience = {
        let conn = state.conn();
        require_member(&conn, &room_id, &auth.user_id)?;
        db::member_ids(&conn, &room_id)?
    };
    let changed = {
        let mut typing = state.typing.lock().unwrap_or_else(|e| e.into_inner());
        let room = typing.entry(room_id.clone()).or_default();
        if req.typing {
            room.insert(auth.user_id.clone(), Instant::now()).is_none()
        } else {
            room.remove(&auth.user_id).is_some()
        }
    };
    if changed {
        let users = typing_users(&state, &state.conn(), &room_id);
        state.publish(audience, WsEvent::Typing { room_id, users });
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn mark_read(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
) -> ApiResult<StatusCode> {
    {
        let conn = state.conn();
        require_member(&conn, &room_id, &auth.user_id)?;
        conn.execute(
            "UPDATE members SET last_read_seq = COALESCE((SELECT MAX(seq) FROM messages WHERE room_id = ?1), 0) \
             WHERE room_id = ?1 AND user_id = ?2",
            params![room_id, auth.user_id],
        )?;
    }
    notify_rooms_changed(&state, vec![auth.user_id]);
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------- attachments

#[derive(Deserialize)]
pub struct AttachQuery {
    filename: String,
    mime: Option<String>,
    #[serde(rename = "replyTo")]
    reply_to: Option<String>,
    txn: Option<String>,
}

pub async fn upload_attachment(
    State(state): State<Shared>,
    auth: Auth,
    Path(room_id): Path<String>,
    Query(q): Query<AttachQuery>,
    body: Bytes,
) -> ApiResult<Json<WireMessage>> {
    if body.is_empty() {
        return Err(ApiError::bad("That file is empty."));
    }
    if body.len() > state.cfg.max_upload_bytes {
        return Err(ApiError::bad(format!(
            "The file is too large (max {} MB).",
            state.cfg.max_upload_bytes / (1024 * 1024)
        )));
    }
    {
        let conn = state.conn();
        require_member(&conn, &room_id, &auth.user_id)?;
    }
    let filename = clean_filename(&q.filename);
    let mime = clean_mime(q.mime.as_deref().unwrap_or(""));
    let kind = AttachmentKind::from_mime(&mime);
    let att_id = new_id("att");
    let dir = state.cfg.data_dir.join("media");
    tokio::fs::create_dir_all(&dir).await?;
    tokio::fs::write(dir.join(&att_id), &body).await?;
    let result = insert_message(
        &state,
        &auth,
        &room_id,
        &filename,
        false,
        q.reply_to.as_deref(),
        Some((&att_id, &filename, &mime, body.len(), kind)),
        q.txn,
    );
    if result.is_err() {
        let _ = tokio::fs::remove_file(dir.join(&att_id)).await;
    }
    Ok(Json(result?))
}

pub async fn download_media(
    State(state): State<Shared>,
    auth: Auth,
    Path(att_id): Path<String>,
) -> ApiResult<Response> {
    if !att_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(ApiError::NotFound);
    }
    let (mime, filename) = {
        let conn = state.conn();
        let row: Option<(String, Option<String>, Option<String>, i64)> = conn
            .query_row(
                "SELECT room_id, att_mime, att_filename, deleted FROM messages WHERE att_id = ?1",
                params![att_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let (room_id, mime, filename, deleted) = row.ok_or(ApiError::NotFound)?;
        if deleted != 0 || !db::is_member(&conn, &room_id, &auth.user_id)? {
            return Err(ApiError::NotFound);
        }
        (
            mime.unwrap_or_else(|| "application/octet-stream".to_owned()),
            filename.unwrap_or_default(),
        )
    };
    let bytes = tokio::fs::read(state.cfg.data_dir.join("media").join(&att_id))
        .await
        .map_err(|_| ApiError::NotFound)?;
    let mut response = bytes.into_response();
    let headers = response.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&mime) {
        headers.insert(header::CONTENT_TYPE, v);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=3600"),
    );
    let _ = filename;
    Ok(response)
}

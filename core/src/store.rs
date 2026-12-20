use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

use rusqlite::{params, Connection, OptionalExtension};

use crate::{
    error::CoreError,
    model::{
        CallState, MemberSummary, Message, ReplyPreview, RoomSummary, RoomVisibility, SendState,
    },
};

/// Local SQLite cache. Rooms, members and messages survive app restarts, so the
/// list and the last open room render before the network answers.
pub(crate) struct Store {
    conn: Mutex<Connection>,
}

impl Store {
    pub(crate) fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).map_err(CoreError::storage)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS rooms (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                topic TEXT,
                visibility TEXT NOT NULL,
                join_code TEXT,
                is_space INTEGER NOT NULL DEFAULT 0,
                is_direct INTEGER NOT NULL DEFAULT 0,
                unread INTEGER NOT NULL DEFAULT 0,
                members INTEGER NOT NULL DEFAULT 0,
                last_message TEXT,
                last_activity_ts INTEGER,
                created_at_ms INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS messages (
                id TEXT PRIMARY KEY,
                client_msg_id TEXT NOT NULL,
                room_id TEXT NOT NULL,
                server_id TEXT,
                sender_id TEXT NOT NULL,
                sender_name TEXT NOT NULL,
                body TEXT NOT NULL,
                is_own INTEGER NOT NULL,
                is_edited INTEGER NOT NULL,
                is_deleted INTEGER NOT NULL,
                timestamp_ms INTEGER NOT NULL,
                send_state TEXT NOT NULL,
                reply_to_json TEXT,
                attachment_json TEXT
             );
             CREATE UNIQUE INDEX IF NOT EXISTS messages_client
                ON messages(room_id, client_msg_id);
             CREATE INDEX IF NOT EXISTS messages_room_ts
                ON messages(room_id, timestamp_ms);
             CREATE TABLE IF NOT EXISTS members (
                room_id TEXT NOT NULL,
                user_id TEXT NOT NULL,
                display_name TEXT NOT NULL,
                is_own INTEGER NOT NULL,
                is_online INTEGER NOT NULL,
                PRIMARY KEY (room_id, user_id)
             );
             CREATE TABLE IF NOT EXISTS meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS calls (
                room_id TEXT PRIMARY KEY,
                state_json TEXT NOT NULL
             );",
        )
        .map_err(CoreError::storage)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, CoreError> {
        self.conn
            .lock()
            .map_err(|_| CoreError::storage("The local cache lock was poisoned."))
    }

    // --- rooms -----------------------------------------------------------

    pub(crate) fn save_room(&self, room: &RoomSummary) -> Result<(), CoreError> {
        self.lock()?
            .execute(
                "INSERT INTO rooms (id, name, topic, visibility, join_code, is_space, is_direct,
                                    unread, members, last_message, last_activity_ts, created_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET
                    name = excluded.name,
                    topic = excluded.topic,
                    visibility = excluded.visibility,
                    join_code = COALESCE(excluded.join_code, rooms.join_code),
                    is_space = excluded.is_space,
                    is_direct = excluded.is_direct,
                    unread = excluded.unread,
                    members = excluded.members,
                    last_message = COALESCE(excluded.last_message, rooms.last_message),
                    last_activity_ts = COALESCE(excluded.last_activity_ts, rooms.last_activity_ts),
                    created_at_ms = MAX(excluded.created_at_ms, rooms.created_at_ms)",
                params![
                    room.id,
                    room.name,
                    room.topic,
                    room.visibility.as_str(),
                    room.join_code,
                    room.is_space as i64,
                    room.is_direct as i64,
                    room.unread as i64,
                    room.members as i64,
                    room.last_message,
                    room.last_activity_ts,
                    room.created_at_ms as i64,
                ],
            )
            .map_err(CoreError::storage)?;
        Ok(())
    }

    pub(crate) fn rooms(&self) -> Result<Vec<RoomSummary>, CoreError> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT id, name, topic, visibility, join_code, is_space, is_direct,
                        unread, members, last_message, last_activity_ts, created_at_ms
                 FROM rooms
                 ORDER BY is_space DESC, COALESCE(last_activity_ts, 0) DESC, name COLLATE NOCASE",
            )
            .map_err(CoreError::storage)?;
        let rows = statement
            .query_map([], |row| {
                Ok(RoomSummary {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    topic: row.get(2)?,
                    visibility: RoomVisibility::parse(row.get::<_, String>(3)?.as_str()),
                    join_code: row.get(4)?,
                    is_space: row.get::<_, i64>(5)? != 0,
                    is_direct: row.get::<_, i64>(6)? != 0,
                    unread: row.get::<_, i64>(7)?.max(0) as u64,
                    members: row.get::<_, i64>(8)?.max(0) as u64,
                    last_message: row.get(9)?,
                    last_activity_ts: row.get(10)?,
                    created_at_ms: row.get::<_, i64>(11)?.max(0) as u64,
                })
            })
            .map_err(CoreError::storage)?;
        let mut rooms = Vec::new();
        for row in rows {
            rooms.push(row.map_err(CoreError::storage)?);
        }
        Ok(rooms)
    }

    pub(crate) fn room(&self, room_id: &str) -> Result<Option<RoomSummary>, CoreError> {
        Ok(self.rooms()?.into_iter().find(|room| room.id == room_id))
    }

    pub(crate) fn touch_room(
        &self,
        room_id: &str,
        preview: &str,
        timestamp_ms: u64,
    ) -> Result<(), CoreError> {
        self.lock()?
            .execute(
                "UPDATE rooms SET last_message = ?2, last_activity_ts = MAX(?3, COALESCE(last_activity_ts, 0))
                 WHERE id = ?1",
                params![room_id, preview, timestamp_ms as i64],
            )
            .map_err(CoreError::storage)?;
        Ok(())
    }

    // --- messages --------------------------------------------------------

    pub(crate) fn save_message(&self, message: &Message) -> Result<(), CoreError> {
        let reply_to = message
            .reply_to
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let attachment = message
            .attachment
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let conn = self.lock()?;
        // Keep one row per (room, client message id): an optimistic echo and the
        // server copy must not both appear in the stream.
        conn.execute(
            "DELETE FROM messages WHERE room_id = ?1 AND client_msg_id = ?2 AND id <> ?3",
            params![message.room_id, message.client_msg_id, message.id],
        )
        .map_err(CoreError::storage)?;
        conn.execute(
            "INSERT INTO messages (id, client_msg_id, room_id, server_id, sender_id, sender_name,
                                   body, is_own, is_edited, is_deleted, timestamp_ms, send_state,
                                   reply_to_json, attachment_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(id) DO UPDATE SET
                client_msg_id = excluded.client_msg_id,
                server_id = excluded.server_id,
                body = excluded.body,
                is_edited = excluded.is_edited,
                is_deleted = excluded.is_deleted,
                timestamp_ms = excluded.timestamp_ms,
                send_state = excluded.send_state,
                reply_to_json = excluded.reply_to_json,
                attachment_json = excluded.attachment_json",
            params![
                message.id,
                message.client_msg_id,
                message.room_id,
                message.server_id,
                message.sender_id,
                message.sender_name,
                message.body,
                message.is_own as i64,
                message.is_edited as i64,
                message.is_deleted as i64,
                message.timestamp_ms as i64,
                send_state_str(message.send_state),
                reply_to,
                attachment,
            ],
        )
        .map_err(CoreError::storage)?;
        Ok(())
    }

    /// Saved messages, oldest first. `limit` keeps the newest window.
    pub(crate) fn messages(&self, room_id: &str, limit: u32) -> Result<Vec<Message>, CoreError> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT id, client_msg_id, room_id, server_id, sender_id, sender_name, body,
                        is_own, is_edited, is_deleted, timestamp_ms, send_state,
                        reply_to_json, attachment_json
                 FROM messages
                 WHERE room_id = ?1
                 ORDER BY timestamp_ms DESC, id DESC
                 LIMIT ?2",
            )
            .map_err(CoreError::storage)?;
        let rows = statement
            .query_map(params![room_id, limit.max(1) as i64], |row| {
                let reply_to: Option<String> = row.get(12)?;
                let attachment: Option<String> = row.get(13)?;
                Ok(Message {
                    id: row.get(0)?,
                    client_msg_id: row.get(1)?,
                    room_id: row.get(2)?,
                    server_id: row.get(3)?,
                    sender_id: row.get(4)?,
                    sender_name: row.get(5)?,
                    body: row.get(6)?,
                    is_own: row.get::<_, i64>(7)? != 0,
                    is_edited: row.get::<_, i64>(8)? != 0,
                    is_deleted: row.get::<_, i64>(9)? != 0,
                    timestamp_ms: row.get::<_, i64>(10)?.max(0) as u64,
                    send_state: parse_send_state(&row.get::<_, String>(11)?),
                    reply_to: reply_to
                        .and_then(|raw| serde_json::from_str::<ReplyPreview>(&raw).ok()),
                    attachment: attachment.and_then(|raw| serde_json::from_str(&raw).ok()),
                })
            })
            .map_err(CoreError::storage)?;
        let mut messages = Vec::new();
        for row in rows {
            messages.push(row.map_err(CoreError::storage)?);
        }
        messages.reverse();
        Ok(messages)
    }

    pub(crate) fn message_by_client_id(
        &self,
        room_id: &str,
        client_msg_id: &str,
    ) -> Result<Option<Message>, CoreError> {
        Ok(self
            .messages(room_id, 2_000)?
            .into_iter()
            .find(|message| message.client_msg_id == client_msg_id))
    }

    pub(crate) fn earliest_timestamp(&self, room_id: &str) -> Result<Option<u64>, CoreError> {
        let conn = self.lock()?;
        let value = conn
            .query_row(
                "SELECT MIN(timestamp_ms) FROM messages WHERE room_id = ?1",
                params![room_id],
                |row| row.get::<_, Option<i64>>(0),
            )
            .optional()
            .map_err(CoreError::storage)?
            .flatten();
        Ok(value.map(|ts| ts.max(0) as u64))
    }

    pub(crate) fn set_send_state(
        &self,
        room_id: &str,
        client_msg_id: &str,
        state: SendState,
    ) -> Result<(), CoreError> {
        self.lock()?
            .execute(
                "UPDATE messages SET send_state = ?3 WHERE room_id = ?1 AND client_msg_id = ?2",
                params![room_id, client_msg_id, send_state_str(state)],
            )
            .map_err(CoreError::storage)?;
        Ok(())
    }

    // --- members ---------------------------------------------------------

    pub(crate) fn replace_members(
        &self,
        room_id: &str,
        members: &[MemberSummary],
    ) -> Result<(), CoreError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction().map_err(CoreError::storage)?;
        tx.execute("DELETE FROM members WHERE room_id = ?1", params![room_id])
            .map_err(CoreError::storage)?;
        {
            let mut statement = tx
                .prepare(
                    "INSERT INTO members (room_id, user_id, display_name, is_own, is_online)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                )
                .map_err(CoreError::storage)?;
            for member in members {
                statement
                    .execute(params![
                        room_id,
                        member.user_id,
                        member.display_name,
                        member.is_own as i64,
                        member.is_online as i64,
                    ])
                    .map_err(CoreError::storage)?;
            }
        }
        tx.commit().map_err(CoreError::storage)?;
        Ok(())
    }

    pub(crate) fn members(&self, room_id: &str) -> Result<Vec<MemberSummary>, CoreError> {
        let conn = self.lock()?;
        let mut statement = conn
            .prepare(
                "SELECT user_id, display_name, is_own, is_online FROM members
                 WHERE room_id = ?1 ORDER BY display_name COLLATE NOCASE",
            )
            .map_err(CoreError::storage)?;
        let rows = statement
            .query_map(params![room_id], |row| {
                Ok(MemberSummary {
                    user_id: row.get(0)?,
                    display_name: row.get(1)?,
                    is_own: row.get::<_, i64>(2)? != 0,
                    is_online: row.get::<_, i64>(3)? != 0,
                })
            })
            .map_err(CoreError::storage)?;
        let mut members = Vec::new();
        for row in rows {
            members.push(row.map_err(CoreError::storage)?);
        }
        Ok(members)
    }

    // --- calls -----------------------------------------------------------

    pub(crate) fn save_call(&self, call: &CallState) -> Result<(), CoreError> {
        let raw = serde_json::to_string(call)?;
        self.lock()?
            .execute(
                "INSERT INTO calls (room_id, state_json) VALUES (?1, ?2)
                 ON CONFLICT(room_id) DO UPDATE SET state_json = excluded.state_json",
                params![call.room_id, raw],
            )
            .map_err(CoreError::storage)?;
        Ok(())
    }

    pub(crate) fn clear_call(&self, room_id: &str) -> Result<(), CoreError> {
        self.lock()?
            .execute("DELETE FROM calls WHERE room_id = ?1", params![room_id])
            .map_err(CoreError::storage)?;
        Ok(())
    }

    // --- meta ------------------------------------------------------------

    pub(crate) fn set_meta(&self, key: &str, value: &str) -> Result<(), CoreError> {
        self.lock()?
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(CoreError::storage)?;
        Ok(())
    }

    pub(crate) fn meta(&self, key: &str) -> Result<Option<String>, CoreError> {
        let conn = self.lock()?;
        conn.query_row(
            "SELECT value FROM meta WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(CoreError::storage)
    }

    /// Wipe all cached data (used by sign out).
    pub(crate) fn clear(&self) -> Result<(), CoreError> {
        let conn = self.lock()?;
        conn.execute_batch(
            "DELETE FROM messages; DELETE FROM members; DELETE FROM rooms;
             DELETE FROM calls; DELETE FROM meta;",
        )
        .map_err(CoreError::storage)?;
        Ok(())
    }
}

fn send_state_str(state: SendState) -> &'static str {
    match state {
        SendState::Sending => "sending",
        SendState::Sent => "sent",
        SendState::Failed => "failed",
    }
}

fn parse_send_state(value: &str) -> SendState {
    match value {
        "sending" => SendState::Sending,
        "failed" => SendState::Failed,
        _ => SendState::Sent,
    }
}

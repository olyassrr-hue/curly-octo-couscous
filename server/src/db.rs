use relay_proto::{AttachmentKind, WireAttachment, WireMessage, WireReply};
use rusqlite::{params, Connection, OptionalExtension};

pub const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;

CREATE TABLE IF NOT EXISTS settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS users (
    id TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    created_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS sessions (
    token_hash TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    device_id TEXT NOT NULL,
    device_name TEXT,
    created_ms INTEGER NOT NULL,
    last_seen_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS rooms (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    topic TEXT,
    is_space INTEGER NOT NULL DEFAULT 0,
    is_direct INTEGER NOT NULL DEFAULT 0,
    is_public INTEGER NOT NULL DEFAULT 0,
    parent_id TEXT REFERENCES rooms(id) ON DELETE CASCADE,
    owner_id TEXT,
    auto_join INTEGER NOT NULL DEFAULT 0,
    created_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS members (
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    last_read_seq INTEGER NOT NULL DEFAULT 0,
    joined_ms INTEGER NOT NULL,
    PRIMARY KEY (room_id, user_id)
);
CREATE INDEX IF NOT EXISTS members_user ON members(user_id);

CREATE TABLE IF NOT EXISTS messages (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    room_id TEXT NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    sender_id TEXT NOT NULL REFERENCES users(id),
    body TEXT NOT NULL,
    is_emote INTEGER NOT NULL DEFAULT 0,
    reply_to TEXT,
    created_ms INTEGER NOT NULL,
    edited_ms INTEGER,
    deleted INTEGER NOT NULL DEFAULT 0,
    att_id TEXT,
    att_filename TEXT,
    att_mime TEXT,
    att_size INTEGER,
    att_kind TEXT
);
CREATE INDEX IF NOT EXISTS messages_room_seq ON messages(room_id, seq);
CREATE INDEX IF NOT EXISTS messages_att ON messages(att_id);
"#;

pub fn open(path: &std::path::Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

pub fn is_member(conn: &Connection, room_id: &str, user_id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT 1 FROM members WHERE room_id = ?1 AND user_id = ?2",
        params![room_id, user_id],
        |_| Ok(()),
    )
    .optional()
    .map(|r| r.is_some())
}

pub fn member_ids(conn: &Connection, room_id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT user_id FROM members WHERE room_id = ?1")?;
    let rows = stmt.query_map(params![room_id], |r| r.get::<_, String>(0))?;
    rows.collect()
}

pub fn display_name(conn: &Connection, user_id: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT display_name FROM users WHERE id = ?1",
        params![user_id],
        |r| r.get(0),
    )
    .optional()
}

const MESSAGE_COLUMNS: &str =
    "m.seq, m.id, m.room_id, m.sender_id, COALESCE(u.display_name, m.sender_id), \
     m.body, m.is_emote, m.created_ms, m.edited_ms, m.deleted, m.reply_to, \
     m.att_id, m.att_filename, m.att_mime, m.att_size, m.att_kind";

fn row_to_message(conn: &Connection, row: &rusqlite::Row<'_>) -> rusqlite::Result<WireMessage> {
    let deleted: bool = row.get::<_, i64>(9)? != 0;
    let reply_id: Option<String> = row.get(10)?;
    let att_id: Option<String> = row.get(11)?;
    let attachment = match (deleted, att_id) {
        (false, Some(id)) => Some(WireAttachment {
            id,
            kind: AttachmentKind::parse(&row.get::<_, Option<String>>(15)?.unwrap_or_default()),
            filename: row.get::<_, Option<String>>(12)?.unwrap_or_default(),
            mime: row.get(13)?,
            size: row.get::<_, Option<i64>>(14)?.map(|v| v.max(0) as u64),
        }),
        _ => None,
    };
    let reply_to = match reply_id {
        Some(id) => reply_preview(conn, &id)?,
        None => None,
    };
    Ok(WireMessage {
        seq: row.get(0)?,
        id: row.get(1)?,
        room_id: row.get(2)?,
        sender_id: row.get(3)?,
        sender_name: row.get(4)?,
        body: if deleted { String::new() } else { row.get(5)? },
        is_emote: row.get::<_, i64>(6)? != 0,
        is_edited: row.get::<_, Option<i64>>(8)?.is_some() && !deleted,
        timestamp_ms: row.get::<_, i64>(7)?.max(0) as u64,
        reply_to: if deleted { None } else { reply_to },
        attachment,
        is_redacted: deleted,
        client_txn: None,
    })
}

fn reply_preview(conn: &Connection, id: &str) -> rusqlite::Result<Option<WireReply>> {
    conn.query_row(
        "SELECT m.id, COALESCE(u.display_name, m.sender_id), m.body, m.deleted, m.att_kind \
         FROM messages m LEFT JOIN users u ON u.id = m.sender_id WHERE m.id = ?1",
        params![id],
        |r| {
            let deleted = r.get::<_, i64>(3)? != 0;
            let body: String = r.get(2)?;
            let snippet: String = body.chars().take(140).collect();
            Ok(WireReply {
                event_id: r.get(0)?,
                sender_name: r.get(1)?,
                body: if deleted {
                    "Message deleted".to_owned()
                } else {
                    snippet
                },
                attachment_kind: r
                    .get::<_, Option<String>>(4)?
                    .map(|k| AttachmentKind::parse(&k)),
            })
        },
    )
    .optional()
}

pub fn load_message(conn: &Connection, id: &str) -> rusqlite::Result<Option<WireMessage>> {
    let sql = format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages m LEFT JOIN users u ON u.id = m.sender_id WHERE m.id = ?1"
    );
    conn.query_row(&sql, params![id], |row| row_to_message(conn, row))
        .optional()
}

/// Returns up to `limit` messages older than `before_seq`, oldest first, and
/// whether more history exists.
pub fn load_page(
    conn: &Connection,
    room_id: &str,
    before_seq: Option<i64>,
    limit: usize,
) -> rusqlite::Result<(Vec<WireMessage>, bool)> {
    let sql = format!(
        "SELECT {MESSAGE_COLUMNS} FROM messages m LEFT JOIN users u ON u.id = m.sender_id \
         WHERE m.room_id = ?1 AND m.seq < ?2 ORDER BY m.seq DESC LIMIT ?3"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        params![room_id, before_seq.unwrap_or(i64::MAX), (limit + 1) as i64],
        |row| row_to_message(conn, row),
    )?;
    let mut messages: Vec<WireMessage> = rows.collect::<Result<_, _>>()?;
    let has_more = messages.len() > limit;
    messages.truncate(limit);
    messages.reverse();
    Ok((messages, has_more))
}

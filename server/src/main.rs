//! Relay server: accounts, rooms, messages, files and live events over HTTPS
//! and one WebSocket. SQLite for storage; a single static binary.

mod api;
mod db;
mod state;
mod util;
mod ws;

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post},
    Router,
};
use relay_proto::{WsEvent, API_PREFIX};
use rusqlite::params;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::broadcast;

use state::{AppState, Config, Shared};
use util::{new_id, now_ms, random_hex};

fn seed_defaults(state: &Shared) -> rusqlite::Result<()> {
    let conn = state.conn();
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM rooms WHERE id = 'space_home'",
            [],
            |_| Ok(()),
        )
        .map(|_| true)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(false),
            other => Err(other),
        })?;
    if exists {
        return Ok(());
    }
    let now = now_ms();
    conn.execute(
        "INSERT INTO rooms (id, name, is_space, is_public, auto_join, created_ms) VALUES ('space_home', ?1, 1, 1, 1, ?2)",
        params![state.cfg.default_space, now],
    )?;
    conn.execute(
        "INSERT INTO rooms (id, name, topic, parent_id, is_public, auto_join, created_ms) \
         VALUES ('room_general', 'general', 'Say hello', 'space_home', 1, 1, ?1)",
        params![now + 1],
    )?;
    Ok(())
}

fn load_invite_code(state: &Shared) -> rusqlite::Result<Option<String>> {
    if state.cfg.registration != "invite" {
        return Ok(None);
    }
    if let Some(code) = &state.cfg.invite_code {
        return Ok(Some(code.clone()));
    }
    let conn = state.conn();
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'invite_code'",
            [],
            |r| r.get(0),
        )
        .ok();
    if let Some(code) = stored {
        return Ok(Some(code));
    }
    let code = random_hex(6);
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('invite_code', ?1)",
        params![code],
    )?;
    Ok(Some(code))
}

fn build_state(cfg: Config) -> Result<Shared, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(&cfg.data_dir)?;
    let conn = db::open(&cfg.data_dir.join("relay.db"))?;
    let (events, _) = broadcast::channel(1024);
    let state: Shared = Arc::new(AppState {
        db: Mutex::new(conn),
        cfg,
        invite_code: Mutex::new(None),
        events,
        typing: Mutex::new(HashMap::new()),
        login_failures: Mutex::new(HashMap::new()),
    });
    seed_defaults(&state)?;
    let code = load_invite_code(&state)?;
    *state.invite_code.lock().unwrap() = code;
    Ok(state)
}

fn router(state: Shared) -> Router {
    let v1 = Router::new()
        .route("/info", get(api::info))
        .route("/register", post(api::register))
        .route("/login", post(api::login))
        .route("/logout", post(api::logout))
        .route("/me", get(api::me))
        .route("/users/{username}", get(api::find_user))
        .route("/rooms", get(api::list_rooms).post(api::create_room))
        .route("/spaces", post(api::create_space))
        .route("/dm", post(api::start_direct))
        .route("/discover", get(api::discover))
        .route("/rooms/{id}/join", post(api::join_room))
        .route("/rooms/{id}/leave", post(api::leave_room))
        .route(
            "/rooms/{id}/members",
            get(api::list_members).post(api::invite),
        )
        .route(
            "/rooms/{id}/messages",
            get(api::list_messages).post(api::send_message),
        )
        .route(
            "/rooms/{id}/messages/{mid}",
            axum::routing::patch(api::edit_message).delete(api::delete_message),
        )
        .route("/rooms/{id}/typing", post(api::set_typing))
        .route("/rooms/{id}/read", post(api::mark_read))
        .route(
            "/rooms/{id}/attachments",
            post(api::upload_attachment).layer(DefaultBodyLimit::max(
                state.cfg.max_upload_bytes + 64 * 1024,
            )),
        )
        .route("/media/{att}", get(api::download_media))
        .route("/events", get(ws::sse))
        .route("/ws", get(ws::upgrade));
    Router::new()
        .route("/health", get(api::health))
        .nest(API_PREFIX, v1)
        .with_state(state)
}

/// Clears stale "is typing" flags if a client vanished without saying so.
fn spawn_typing_sweeper(state: Shared) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        loop {
            tick.tick().await;
            let expired: Vec<String> = {
                let mut typing = state.typing.lock().unwrap_or_else(|e| e.into_inner());
                let mut rooms = Vec::new();
                for (room, users) in typing.iter_mut() {
                    let before = users.len();
                    users.retain(|_, at| at.elapsed() < Duration::from_secs(6));
                    if users.len() != before {
                        rooms.push(room.clone());
                    }
                }
                typing.retain(|_, users| !users.is_empty());
                rooms
            };
            for room in expired {
                let (audience, users) = {
                    let conn = state.conn();
                    (
                        db::member_ids(&conn, &room).unwrap_or_default(),
                        api::typing_users(&state, &conn, &room),
                    )
                };
                state.publish(
                    audience,
                    WsEvent::Typing {
                        room_id: room,
                        users,
                    },
                );
            }
        }
    });
}

fn print_help() {
    println!(
        "relay-server {}\n\n\
         USAGE:\n  relay-server                         run the server\n  \
         relay-server create-user <name> <password> [display name]\n  \
         relay-server invite-code             print the current invite code\n\n\
         ENVIRONMENT:\n  RELAY_BIND            listen address (default 0.0.0.0:8080)\n  \
         RELAY_DATA_DIR        database and uploads (default ./data)\n  \
         RELAY_SERVER_NAME     shown in clients (default Relay)\n  \
         RELAY_REGISTRATION    open | invite | closed (default invite)\n  \
         RELAY_INVITE_CODE     fixed invite code (default: generated once)\n  \
         RELAY_MAX_UPLOAD_MB   upload limit, 1-512 (default 25)\n  \
         RELAY_DEFAULT_SPACE   name of the space new users join (default Home)",
        env!("CARGO_PKG_VERSION")
    );
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "relay_server=info,warn".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cfg = Config::from_env();

    match args.first().map(String::as_str) {
        Some("-h") | Some("--help") | Some("help") => {
            print_help();
            return Ok(());
        }
        Some("create-user") => {
            let (Some(name), Some(password)) = (args.get(1), args.get(2)) else {
                eprintln!("Usage: relay-server create-user <name> <password> [display name]");
                std::process::exit(2);
            };
            let state = build_state(cfg)?;
            let display = args.get(3).map(String::as_str);
            let name = name.to_ascii_lowercase();
            match api::create_user_record(&state, &name, password, display) {
                Ok(id) => println!("Created user '{id}'."),
                Err(e) => {
                    eprintln!("Could not create the user: {e:?}");
                    std::process::exit(1);
                }
            }
            return Ok(());
        }
        Some("invite-code") => {
            let state = build_state(cfg)?;
            match state.invite_code.lock().unwrap().clone() {
                Some(code) => println!("{code}"),
                None => println!(
                    "Registration mode is '{}', so there is no invite code.",
                    state.cfg.registration
                ),
            }
            return Ok(());
        }
        Some(other) => {
            eprintln!("Unknown command '{other}'.\n");
            print_help();
            std::process::exit(2);
        }
        None => {}
    }

    let bind = cfg.bind.clone();
    let state = build_state(cfg)?;
    spawn_typing_sweeper(state.clone());

    tracing::info!(
        "Relay server {} starting on {bind}",
        env!("CARGO_PKG_VERSION")
    );
    tracing::info!("Registration mode: {}", state.cfg.registration);
    if let Some(code) = state.invite_code.lock().unwrap().as_ref() {
        tracing::info!("Invite code for new accounts: {code}");
    }
    let _ = (new_id, Instant::now); // keep helpers linked for tests
    let listener = tokio::net::TcpListener::bind(&bind).await?;
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

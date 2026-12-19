use serde::{Deserialize, Serialize};

use crate::model::{MemberSummary, Message, RoomSummary, SessionInfo, SyncPhase};

/// Typed events pushed from the core to the UI shell.
///
/// Serialized as `{ "type": "roomsUpdated", ... }`. On desktop the Tauri shell
/// forwards these on the `core://event` channel; another host can forward them
/// to its own UI layer without changing the core.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CoreEvent {
    SessionChanged {
        session: Option<SessionInfo>,
    },
    SyncState {
        state: SyncPhase,
        detail: Option<String>,
    },
    RoomsUpdated {
        rooms: Vec<RoomSummary>,
    },
    TimelineUpdated {
        room_id: String,
        messages: Vec<Message>,
    },
    Typing {
        room_id: String,
        users: Vec<MemberSummary>,
    },
    Error {
        message: String,
    },
}

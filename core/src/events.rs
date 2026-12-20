use serde::{Deserialize, Serialize};

use crate::model::{
    CallSignal, CallState, MemberSummary, Message, RoomSummary, SessionInfo, SyncPhase,
};

/// Typed events pushed from the core to the host UI.
///
/// Serialized as `{ "type": "roomsUpdated", ... }`. On iOS the C ABI forwards
/// each event as JSON to the registered Swift callback.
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
    MembersUpdated {
        room_id: String,
        members: Vec<MemberSummary>,
    },
    Typing {
        room_id: String,
        users: Vec<MemberSummary>,
    },
    CallUpdated {
        call: Option<CallState>,
    },
    /// Raw signaling for WebRTC (SDP offer/answer, ICE candidate).
    CallSignalReceived {
        signal: CallSignal,
    },
    Error {
        message: String,
    },
}

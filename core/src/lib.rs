//! `relay-core` is the standalone engine behind Relay on iOS and desktop.
//!
//! It speaks a plain WebSocket + REST/JSON protocol to a configurable server,
//! caches rooms and messages in a local SQLite database, keeps an optimistic
//! message queue for local echoes, and models call state for WebRTC/CallKit.
//! There is no Matrix code, no HTML/JS and no webview dependency.
//!
//! The C ABI in [`ffi`] is the Swift entry point. The host passes a writable
//! data directory; the core never guesses OS paths.

#![recursion_limit = "256"]

mod calls;
mod client;
mod error;
mod events;
mod ffi;
mod model;
mod protocol;
mod store;

pub use client::{Core, SignInRequest};
pub use error::CoreError;
pub use events::CoreEvent;
pub use ffi::{relay_core_call, RelayEventCallback};
pub use model::{
    Attachment, AttachmentKind, BootstrapResponse, CallAction, CallDirection, CallPhase,
    CallSignal, CallSignalKind, CallState, CreateRoomRequest, MemberSummary, Message, RoomSummary,
    RoomView, RoomVisibility, SendState, SessionInfo, SyncPhase,
};

/// Largest text message accepted from the composer (bytes of UTF-8).
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// HTTP/WebSocket protocol version this core speaks.
pub const PROTOCOL_VERSION: u32 = 1;

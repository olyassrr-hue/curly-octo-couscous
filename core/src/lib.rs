//! `relay-core` is the platform-neutral client behind Relay.
//!
//! It talks to a Relay server over HTTPS (REST for actions, server-sent
//! events for live updates), keeps the session on disk and exposes typed
//! snapshots and events. It has no desktop, filesystem-path or UI
//! dependencies: the host passes a writable data directory and receives
//! events. Desktop and iOS shells only translate those into UI calls.

mod client;
mod error;
mod events;
mod model;

pub use client::{LoginRequest, RelayCore, ServerSummary, SignUpRequest};
pub use error::CoreError;
pub use events::CoreEvent;
pub use model::{
    Attachment, AttachmentKind, BootstrapResponse, MemberSummary, Message, ReplyPreview,
    RoomSummary, RoomView, SendState, SessionInfo, SyncPhase,
};

/// Largest file Relay uploads from the composer (25 MiB). The server enforces
/// its own configurable limit as well.
pub const MAX_UPLOAD_BYTES: usize = 25 * 1024 * 1024;
/// Largest media file Relay loads into the UI as a data URL (25 MiB).
pub const MAX_MEDIA_FETCH_BYTES: usize = 25 * 1024 * 1024;

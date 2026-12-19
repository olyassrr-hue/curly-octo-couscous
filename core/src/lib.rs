//! `relay-core` is the platform-neutral Matrix layer behind Relay.
//!
//! It owns the Matrix client, encrypted SQLite store, sync loop, timelines and
//! all room actions. It has no desktop, filesystem-path or UI dependencies:
//! the host passes a writable data directory and receives typed snapshots and
//! events. Desktop and iOS shells only translate those into UI calls.

#![recursion_limit = "256"]

mod actions;
mod client;
mod convert;
mod error;
mod events;
mod model;
mod rooms;

pub use client::{LoginRequest, MatrixCore};
pub use error::CoreError;
pub use events::CoreEvent;
pub use model::{
    Attachment, AttachmentKind, BootstrapResponse, MemberSummary, Message, ReplyPreview,
    RoomSummary, RoomView, SendState, SessionInfo, SyncPhase,
};

/// Largest file Relay uploads from the composer (10 MiB).
pub const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
/// Largest media file Relay loads into the UI as a data URL (25 MiB).
pub const MAX_MEDIA_FETCH_BYTES: usize = 25 * 1024 * 1024;

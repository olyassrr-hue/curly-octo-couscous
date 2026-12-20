//! `relay-core` is the engine behind Relay on iOS and desktop.
//!
//! It talks to [Supabase](https://supabase.com): email + password auth or Sign
//! in with Apple, PostgREST for rooms and messages. There is no server of your
//! own to run, no WebSocket layer, no Matrix code and no webview dependency.
//!
//! The C ABI in [`ffi`] is the Swift entry point. The host passes a writable
//! data directory; the core never guesses OS paths.

mod client;
mod error;
mod events;
mod ffi;
mod model;
mod protocol;

pub use client::{
    AppleSignInRequest, Core, PasswordResetRequest, PasswordUpdateRequest, SignInRequest,
};
pub use error::CoreError;
pub use events::CoreEvent;
pub use ffi::{relay_core_call, RelayEventCallback};
pub use model::{
    BootstrapResponse, CreateRoomRequest, MediaKind, MemberSummary, Message, RoomSummary, RoomView,
    SendState, SessionInfo, SyncPhase,
};

/// Largest text message accepted from the composer (bytes of UTF-8).
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Largest picture or voice note accepted (bytes). Matches the bucket limit.
pub const MAX_MEDIA_BYTES: u64 = 25 * 1024 * 1024;
/// Version of the core API. Raised when a method or a snapshot shape changes.
pub const PROTOCOL_VERSION: u32 = 5;

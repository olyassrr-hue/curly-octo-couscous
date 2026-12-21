use std::fmt::Display;

/// Errors returned by the client core. Hosts turn these into their own error type.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("You are not signed in.")]
    NotAuthenticated,
    #[error("Already signed in. Sign out first.")]
    AlreadyAuthenticated,
    #[error("Room not found: {0}")]
    RoomNotFound(String),
    #[error("{0}")]
    InvalidInput(String),
    #[error("Could not reach the server. Check the address and your connection. ({0})")]
    Network(String),
    /// A message the server sent back, already written for people.
    #[error("{0}")]
    Server(String),
    #[error("Storage error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Data error: {0}")]
    Serde(#[from] serde_json::Error),
    #[error("{0}")]
    Other(String),
}

impl CoreError {
    pub(crate) fn other(error: impl Display) -> Self {
        Self::Other(error.to_string())
    }
}

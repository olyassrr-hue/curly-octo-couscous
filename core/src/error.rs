use std::fmt::Display;

/// Errors returned by the core. Hosts turn these into their own error type.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("You are not signed in.")]
    NotAuthenticated,
    #[error("Set a server address first.")]
    NotConfigured,
    #[error("Room not found: {0}")]
    RoomNotFound(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Network error: {0}")]
    Network(String),
    #[error("Server error: {0}")]
    Server(String),
    #[error("Storage error: {0}")]
    Storage(String),
    #[error("File error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Data error: {0}")]
    Serde(#[from] serde_json::Error),
}

impl CoreError {
    pub(crate) fn network(error: impl Display) -> Self {
        Self::Network(error.to_string())
    }

    pub(crate) fn server(error: impl Display) -> Self {
        Self::Server(error.to_string())
    }

    pub(crate) fn storage(error: impl Display) -> Self {
        Self::Storage(error.to_string())
    }
}

use std::fmt::Display;

/// Errors returned by the Matrix core. Hosts turn these into their own error type.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("You are not signed in.")]
    NotAuthenticated,
    #[error("Already signed in. Sign out first.")]
    AlreadyAuthenticated,
    #[error("Room not found: {0}")]
    RoomNotFound(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Matrix error: {0}")]
    Matrix(#[from] matrix_sdk::Error),
    #[error("Could not start the Matrix client: {0}")]
    ClientBuild(#[from] matrix_sdk::ClientBuildError),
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

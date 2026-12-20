use std::fmt::Display;

/// Errors returned by the core. Hosts turn these into their own error type.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("You are not signed in.")]
    NotAuthenticated,
    #[error("Set the Supabase project first.")]
    NotConfigured,
    /// The access token expired. The core refreshes it and tries again.
    #[error("The Supabase token expired.")]
    Unauthorized,
    /// An auth answer with the Supabase code kept, so a wrong password and a
    /// missing account can be told apart.
    #[error("{message}")]
    Auth { code: String, message: String },
    #[error("Room not found: {0}")]
    RoomNotFound(String),
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("Network error: {0}")]
    Network(String),
    #[error("Supabase error: {0}")]
    Server(String),
    #[error("Storage error: {0}")]
    Storage(String),
    #[error("File error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Data error: {0}")]
    Serde(#[from] serde_json::Error),
}

impl CoreError {
    pub(crate) fn invalid(message: impl Display) -> Self {
        Self::InvalidInput(message.to_string())
    }

    pub(crate) fn network(error: impl Display) -> Self {
        Self::Network(error.to_string())
    }

    pub(crate) fn server(error: impl Display) -> Self {
        Self::Server(error.to_string())
    }

    /// The Supabase code of an auth answer, when there is one.
    pub(crate) fn auth_code(&self) -> &str {
        match self {
            Self::Auth { code, .. } => code,
            _ => "",
        }
    }
}

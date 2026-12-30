use thiserror::Error;

/// Unified engine error. Callers can distinguish "no bus" from transport failures.
#[derive(Debug, Error)]
pub enum CommuteError {
    #[error("network error: {0}")]
    Network(String),

    #[error("no upcoming bus: {0}")]
    NoUpcomingBus(String),

    #[error("data error: {0}")]
    Data(String),

    #[error("store error: {0}")]
    Store(String),

    #[error("profile error: {0}")]
    Profile(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}

impl From<rusqlite::Error> for CommuteError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Store(value.to_string())
    }
}

impl From<reqwest::Error> for CommuteError {
    fn from(value: reqwest::Error) -> Self {
        Self::Network(value.to_string())
    }
}

impl From<serde_json::Error> for CommuteError {
    fn from(value: serde_json::Error) -> Self {
        Self::Data(value.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CommuteError>;

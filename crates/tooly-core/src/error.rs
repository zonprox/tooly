use std::future::Future;
use std::pin::Pin;
use thiserror::Error;

pub type Result<T> = std::result::Result<T, ToolyError>;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Error)]
pub enum ToolyError {
    #[error(
        "Administrative privileges are required for '{0}'. Please restart Tooly as Administrator."
    )]
    ElevationRequired(String),

    #[error("Operation cancelled by user")]
    Cancelled,

    #[error("Security violation: {0}")]
    SecurityViolation(String),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Critical lockout defense triggered: {0}")]
    LockoutDefenseTriggered(String),

    #[error(
        "Insufficient disk space on '{path}': required {required_bytes} bytes (with safety headroom), available {available_bytes} bytes"
    )]
    InsufficientDiskSpace {
        path: String,
        required_bytes: u64,
        available_bytes: u64,
    },

    #[error("Integrity verification failed: {0}")]
    IntegrityMismatch(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Registry error: {0}")]
    Registry(String),

    #[error("Process error: {0}")]
    Process(String),

    #[error("Network error: {0}")]
    Network(String),

    #[error("WMI error: {0}")]
    Wmi(String),

    #[error("COM error: {0}")]
    Com(String),

    #[error("I/O error: {0}")]
    Io(String),
}

impl From<std::io::Error> for ToolyError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value.to_string())
    }
}

impl From<serde_json::Error> for ToolyError {
    fn from(value: serde_json::Error) -> Self {
        Self::Io(format!("JSON error: {value}"))
    }
}

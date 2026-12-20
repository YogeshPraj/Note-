//! Presentation failures are distinct from a user cancelling a dialog.
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiError {
    Detached,
    InvalidInput(&'static str),
    Unsupported(&'static str),
    Backend { operation: &'static str, detail: String },
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Detached => f.write_str("The UI owner has been destroyed"),
            Self::InvalidInput(message) => f.write_str(message),
            Self::Unsupported(operation) => write!(f, "This backend does not support {operation}"),
            Self::Backend { operation, detail } => write!(f, "{operation}: {detail}"),
        }
    }
}
impl std::error::Error for UiError {}
pub type Result<T> = std::result::Result<T, UiError>;

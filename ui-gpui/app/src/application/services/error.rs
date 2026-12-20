use notepp_core::error::Error as CoreError;
use std::{fmt, io};

/// Why a service command could not finish. Messages never contain secrets.
#[derive(Debug)]
pub(crate) enum ServiceError {
    Core(CoreError),
    Io(io::Error),
    /// The command needs something that is not there (a selection, a saved file, a text document).
    Missing(&'static str),
    /// The document changed or closed while a worker ran; its result was discarded.
    Stale(&'static str),
    /// The service is not available in this build or on this system.
    Unavailable(&'static str),
    Busy(&'static str),
}

impl fmt::Display for ServiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Core(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
            Self::Missing(what) | Self::Stale(what) | Self::Unavailable(what) | Self::Busy(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for ServiceError {}

impl From<CoreError> for ServiceError {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

impl From<io::Error> for ServiceError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub(crate) type ServiceResult<T> = Result<T, ServiceError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_shown_as_written() {
        assert_eq!(ServiceError::Stale("Document changed during the request.").to_string(), "Document changed during the request.");
        assert!(ServiceError::from(io::Error::other("disk")).to_string().contains("disk"));
        assert_eq!(ServiceError::from(CoreError::Locked).to_string(), CoreError::Locked.to_string());
    }
}

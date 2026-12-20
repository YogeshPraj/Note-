//! The one error type of the native services.

use std::fmt;
use std::io;

/// Why a native service could not do what was asked.
#[derive(Debug)]
pub(crate) enum NativeError {
    /// A Win32 call failed; `code` is its last-error (or status) value.
    Os { call: &'static str, code: u32 },
    /// An ordinary file, process or thread operation failed.
    Io(io::Error),
    /// The window handle is null or no longer exists.
    InvalidWindow,
    /// An argument cannot be handed to the system (embedded NUL, wrong pixel count, relative path...).
    InvalidInput(&'static str),
    /// Another capture is already under way.
    Busy,
    /// The worker that owns the resource has ended.
    Stopped,
    /// A worker did not answer in time.
    TimedOut(&'static str),
    /// This system has no such service; the rest of the application works without it.
    #[cfg(not(windows))]
    Unsupported(&'static str),
}

impl fmt::Display for NativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Os { call, code } => write!(f, "{call} failed (Windows error {code})"),
            Self::Io(error) => write!(f, "{error}"),
            Self::InvalidWindow => f.write_str("The window no longer exists"),
            Self::InvalidInput(what) => write!(f, "Invalid request: {what}"),
            Self::Busy => f.write_str("A capture is already in progress"),
            Self::Stopped => f.write_str("The background worker has stopped"),
            Self::TimedOut(what) => write!(f, "{what} did not respond in time"),
            #[cfg(not(windows))]
            Self::Unsupported(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for NativeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for NativeError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

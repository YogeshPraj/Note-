//! Typed failures of the search, replace, mark and Find in Files workflows.
use notepp_core::error::Error as CoreError;
use std::{fmt, io, path::PathBuf};

#[derive(Debug)]
pub(crate) enum SearchError {
    /// The pattern is empty, malformed or backtracks too much.
    Pattern(CoreError),
    /// More matches than the explicit working limit; nothing was changed.
    TooManyMatches(usize),
    /// A replacement would cut a CR LF line ending in two.
    SplitsLineEnding,
    /// Results or a document no longer match what the search saw.
    Stale(&'static str),
    Cancelled,
    NotAFolder(PathBuf),
    Io(PathBuf, io::Error),
    /// A document or editor refusal (read-only, 8 MiB / 64 KiB limits, busy).
    Document(io::Error),
    /// No text document is selected.
    NoDocument,
    /// The document is read-only.
    ReadOnly,
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Pattern(error) => write!(f, "{error}"),
            Self::TooManyMatches(limit) => write!(f, "More than {limit} matches; narrow the search. Nothing was changed."),
            Self::SplitsLineEnding => f.write_str("A search match splits a CRLF line ending; nothing was changed."),
            Self::Stale(what) => write!(f, "{what} changed since the search; run it again."),
            Self::Cancelled => f.write_str("Search cancelled."),
            Self::NotAFolder(path) => write!(f, "\"{}\" is not a readable folder.", path.display()),
            Self::Io(path, error) => write!(f, "Cannot read \"{}\": {error}", path.display()),
            Self::Document(error) => write!(f, "{error}"),
            Self::NoDocument => f.write_str("Select a text document first."),
            Self::ReadOnly => f.write_str("The document is read-only; nothing was replaced."),
        }
    }
}

impl std::error::Error for SearchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Pattern(error) => Some(error),
            Self::Io(_, error) | Self::Document(error) => Some(error),
            _ => None,
        }
    }
}

impl From<CoreError> for SearchError {
    fn from(error: CoreError) -> Self {
        Self::Pattern(error)
    }
}

impl From<io::Error> for SearchError {
    fn from(error: io::Error) -> Self {
        Self::Document(error)
    }
}

impl From<SearchError> for io::Error {
    fn from(error: SearchError) -> Self {
        match error {
            SearchError::Document(error) => error,
            other => Self::other(other.to_string()),
        }
    }
}

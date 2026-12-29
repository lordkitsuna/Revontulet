//! `DemuxError`: why a file cannot be read here.

use std::error::Error;
use std::fmt;
use std::io;

/// Why a file cannot be read here.
#[derive(Debug)]
pub enum DemuxError {
    /// Reading the file failed.
    Io(io::Error),
    /// The file may be fine, but this crate does not read such files.
    NotSupported(String),
    /// The file breaks the rules of its container.
    Invalid {
        container: &'static str,
        reason: String,
    },
}

impl DemuxError {
    pub(crate) fn invalid(container: &'static str, reason: impl Into<String>) -> Self {
        Self::Invalid {
            container,
            reason: reason.into(),
        }
    }

    pub(crate) fn not_supported(what: impl Into<String>) -> Self {
        Self::NotSupported(what.into())
    }
}

impl From<io::Error> for DemuxError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for DemuxError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "reading the file: {error}"),
            Self::NotSupported(what) => write!(formatter, "{what} is not supported"),
            Self::Invalid { container, reason } => {
                write!(formatter, "invalid {container} file: {reason}")
            }
        }
    }
}

impl Error for DemuxError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::NotSupported(_) | Self::Invalid { .. } => None,
        }
    }
}

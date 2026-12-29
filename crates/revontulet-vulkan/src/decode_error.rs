//! `DecodeError`: why a stream cannot be decoded here.

use std::error::Error;
use std::fmt;

/// The stream is broken, or uses something these decoders do not handle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The bitstream does not follow its specification.
    InvalidStream(String),
    /// A valid feature that is not handled (interlacing, data
    /// partitioning, ...).
    Unsupported(&'static str),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidStream(reason) => write!(formatter, "invalid stream: {reason}"),
            Self::Unsupported(feature) => {
                write!(formatter, "not supported by the GPU decoder: {feature}")
            }
        }
    }
}

impl Error for DecodeError {}

//! `VideoError`: why a [`FrameDecoder`](crate::FrameDecoder) stopped.

use std::error::Error;
use std::fmt;

use crate::decode_error::DecodeError;
use crate::gpu_error::GpuError;

/// Why a [`FrameDecoder`](crate::FrameDecoder) stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VideoError {
    /// The video is broken, or uses something that is not handled.
    Stream(DecodeError),
    /// The GPU cannot do it, or failed.
    Gpu(GpuError),
}

impl From<DecodeError> for VideoError {
    fn from(error: DecodeError) -> Self {
        Self::Stream(error)
    }
}

impl From<GpuError> for VideoError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl fmt::Display for VideoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stream(error) => error.fmt(formatter),
            Self::Gpu(error) => error.fmt(formatter),
        }
    }
}

impl Error for VideoError {}

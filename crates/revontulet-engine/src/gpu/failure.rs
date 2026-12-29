//! What goes wrong on the GPU, as errors for the caller.

use revontulet_api::Error;
use revontulet_vulkan::GpuError;

/// The error for a failure of the GPU.
pub(crate) fn failed(error: &GpuError) -> Error {
    match error {
        GpuError::DeviceLost { .. } => Error::GpuReset,
        error => wrong(error.to_string()),
    }
}

/// The error for work that makes no sense.
pub(crate) fn wrong(reason: impl Into<String>) -> Error {
    Error::Gpu {
        reason: reason.into(),
    }
}

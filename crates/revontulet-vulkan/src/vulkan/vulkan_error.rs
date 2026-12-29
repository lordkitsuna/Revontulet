//! `GpuError::vulkan`: the error for a failed Vulkan call.

use vulkanalia::vk;

use crate::gpu_error::GpuError;

impl GpuError {
    /// `call` answered `code`.
    pub(crate) fn vulkan(call: &'static str, code: vk::ErrorCode) -> Self {
        if code == vk::ErrorCode::DEVICE_LOST {
            return Self::DeviceLost { call };
        }
        Self::Vulkan {
            call,
            code: code.to_string(),
        }
    }
}

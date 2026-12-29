//! `MemoryBlock`: memory on the GPU that shaders read and write.

use std::sync::Arc;

use vulkanalia::vk;
use vulkanalia::vk::Handle;

use crate::gpu_error::GpuError;
use crate::vulkan::gpu_memory;
use crate::vulkan::video_device::VideoDevice;

/// A buffer in the GPU's own memory. The host cannot see it.
pub(crate) struct MemoryBlock {
    device: Arc<VideoDevice>,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    size: usize,
}

impl MemoryBlock {
    pub(crate) fn new(device: &Arc<VideoDevice>, size: usize) -> Result<Self, GpuError> {
        use vulkanalia::vk::DeviceV1_0;

        let info = vk::BufferCreateInfo {
            size: size as vk::DeviceSize,
            usage: vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::TRANSFER_SRC
                | vk::BufferUsageFlags::TRANSFER_DST,
            sharing_mode: vk::SharingMode::EXCLUSIVE,
            ..Default::default()
        };
        let raw = device.device();
        // SAFETY: `info` is well-formed and lives for the call.
        let buffer = unsafe { raw.create_buffer(&info, None) }
            .map_err(|code| device.error("vkCreateBuffer", code))?;
        let mut this = Self {
            device: Arc::clone(device),
            buffer,
            memory: vk::DeviceMemory::null(),
            size,
        };
        // SAFETY: `buffer` was just made on this device.
        let requirements = unsafe { raw.get_buffer_memory_requirements(buffer) };
        let wanted = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        this.memory = gpu_memory::allocate(device, requirements, wanted)?;
        // SAFETY: the memory fits the buffer's requirements and is bound once.
        unsafe { raw.bind_buffer_memory(buffer, this.memory, 0) }
            .map_err(|code| device.error("vkBindBufferMemory", code))?;
        Ok(this)
    }

    pub(crate) fn device(&self) -> &Arc<VideoDevice> {
        &self.device
    }

    pub(crate) fn buffer(&self) -> vk::Buffer {
        self.buffer
    }

    pub(crate) fn size(&self) -> usize {
        self.size
    }
}

impl Drop for MemoryBlock {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        let raw = self.device.device();
        // SAFETY: submissions hold the blocks they use until the GPU is done
        // with them, so nothing uses this one.
        unsafe {
            raw.destroy_buffer(self.buffer, None);
            if !self.memory.is_null() {
                raw.free_memory(self.memory, None);
            }
        }
    }
}

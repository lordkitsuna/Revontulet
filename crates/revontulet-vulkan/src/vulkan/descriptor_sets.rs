//! `DescriptorSets`: tells the shaders of one submission where their memory is.

use std::sync::Arc;

use vulkanalia::vk;

use crate::gpu_error::GpuError;
use crate::shader_code::MAX_BINDINGS;
use crate::vulkan::compute_shader::ComputeShader;
use crate::vulkan::video_device::VideoDevice;

/// Room for the bindings of a number of shader runs, used again for each
/// submission.
pub(crate) struct DescriptorSets {
    device: Arc<VideoDevice>,
    pool: vk::DescriptorPool,
    capacity: usize,
}

/// A part of a buffer.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BoundRange {
    pub(crate) buffer: vk::Buffer,
    pub(crate) offset: usize,
    pub(crate) size: usize,
}

impl DescriptorSets {
    /// Room for `capacity` runs.
    pub(crate) fn new(device: &Arc<VideoDevice>, capacity: usize) -> Result<Self, GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::HasBuilder;

        let too_many = |_| GpuError::NotSupported(format!("{capacity} shader runs at once"));
        let sizes = [vk::DescriptorPoolSize {
            type_: vk::DescriptorType::STORAGE_BUFFER,
            descriptor_count: u32::try_from(capacity.saturating_mul(MAX_BINDINGS))
                .map_err(too_many)?,
        }];
        let info = vk::DescriptorPoolCreateInfo::builder()
            .max_sets(u32::try_from(capacity).map_err(too_many)?)
            .pool_sizes(&sizes);
        // SAFETY: `info` and the sizes live for the call.
        let pool = unsafe { device.device().create_descriptor_pool(&info, None) }
            .map_err(|code| device.error("vkCreateDescriptorPool", code))?;
        Ok(Self {
            device: Arc::clone(device),
            pool,
            capacity,
        })
    }

    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    /// Makes room again.
    ///
    /// # Safety
    /// The GPU is done with every set added before.
    pub(crate) unsafe fn clear(&mut self) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_0;

        let flags = vk::DescriptorPoolResetFlags::empty();
        // SAFETY: the caller makes sure that no set of the pool is in use.
        unsafe { self.device.device().reset_descriptor_pool(self.pool, flags) }
            .map_err(|code| self.device.error("vkResetDescriptorPool", code))
    }

    /// The set for one run of `shader`, with one range for each binding.
    ///
    /// # Safety
    /// The ranges lie inside live buffers for storage. The buffers and the
    /// shader stay alive until the GPU is done with the set.
    pub(crate) unsafe fn add(
        &mut self,
        shader: &ComputeShader,
        ranges: &[BoundRange],
    ) -> Result<vk::DescriptorSet, GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::HasBuilder;

        debug_assert_eq!(ranges.len(), shader.binding_count(), "one for each binding");
        let raw = self.device.device();
        let layouts = [shader.set_layout()];
        let info = vk::DescriptorSetAllocateInfo::builder()
            .descriptor_pool(self.pool)
            .set_layouts(&layouts);
        // SAFETY: the pool and the layout belong to this device; `&mut self`
        // keeps other threads from the pool.
        let sets = unsafe { raw.allocate_descriptor_sets(&info) }
            .map_err(|code| self.device.error("vkAllocateDescriptorSets", code))?;
        let set = sets[0];
        let mut buffers = Vec::with_capacity(ranges.len());
        for range in ranges {
            buffers.push([vk::DescriptorBufferInfo {
                buffer: range.buffer,
                offset: range.offset as vk::DeviceSize,
                range: range.size as vk::DeviceSize,
            }]);
        }
        let mut writes = Vec::with_capacity(ranges.len());
        for (number, buffer) in buffers.iter().enumerate() {
            writes.push(
                vk::WriteDescriptorSet::builder()
                    .dst_set(set)
                    .dst_binding(u32::try_from(number).expect("at most 16 bindings"))
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(buffer),
            );
        }
        // SAFETY: the set is new and not in use; its layout has these
        // bindings; the caller vouches for the ranges.
        unsafe { raw.update_descriptor_sets(&writes, &[] as &[vk::CopyDescriptorSet]) };
        Ok(set)
    }
}

impl Drop for DescriptorSets {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        // SAFETY: the owner waits for the GPU before it drops this.
        unsafe {
            self.device
                .device()
                .destroy_descriptor_pool(self.pool, None)
        };
    }
}

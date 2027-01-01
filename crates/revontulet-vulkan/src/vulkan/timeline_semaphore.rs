//! `TimelineSemaphore`: a count that finished GPU work raises, which the host
//! and other GPU work can wait for.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use vulkanalia::vk;

use crate::gpu_error::GpuError;
use crate::vulkan::video_device::VideoDevice;

pub(crate) struct TimelineSemaphore {
    device: Arc<VideoDevice>,
    semaphore: vk::Semaphore,
    /// The highest value that submitted work will signal.
    promised: AtomicU64,
}

impl TimelineSemaphore {
    pub(crate) fn new(device: &Arc<VideoDevice>) -> Result<Self, GpuError> {
        use vulkanalia::vk::DeviceV1_0;

        let mut kind = vk::SemaphoreTypeCreateInfo {
            semaphore_type: vk::SemaphoreType::TIMELINE,
            initial_value: 0,
            ..Default::default()
        };
        let info = vk::SemaphoreCreateInfo {
            next: (&raw mut kind).cast(),
            ..Default::default()
        };
        // SAFETY: timeline semaphores are enabled on the device; `info`
        // and its chain live for the call.
        let semaphore = unsafe { device.device().create_semaphore(&info, None) }
            .map_err(|code| GpuError::vulkan("vkCreateSemaphore", code))?;
        Ok(Self {
            device: Arc::clone(device),
            semaphore,
            promised: AtomicU64::new(0),
        })
    }

    pub(crate) fn handle(&self) -> vk::Semaphore {
        self.semaphore
    }

    /// The highest value that submitted work will signal; 0 before any.
    pub(crate) fn promised(&self) -> u64 {
        self.promised.load(Ordering::Acquire)
    }

    /// Work was submitted that signals `value`.
    pub(crate) fn promise(&self, value: u64) {
        self.promised.store(value, Ordering::Release);
    }

    /// Whether at least `count` submissions are not done yet, if each signals the next higher
    /// value.
    pub(crate) fn has_in_flight(&self, count: u64) -> Result<bool, GpuError> {
        // Once this one is done, fewer than `count` are left.
        match (self.promised() + 1).checked_sub(count) {
            None | Some(0) => Ok(false),
            Some(value) => Ok(!self.wait_for(value, 0)?),
        }
    }

    /// Waits until the work that signals `value`, and all before it, is done.
    pub(crate) fn wait(&self, value: u64) -> Result<(), GpuError> {
        // Without a limit: the driver resets a hung GPU, which ends the wait
        // with a lost device.
        self.wait_for(value, u64::MAX).map(|_| ())
    }

    /// Waits for at most `nanoseconds`. Returns whether the work that signals `value`, and all
    /// before it, is done.
    fn wait_for(&self, value: u64, nanoseconds: u64) -> Result<bool, GpuError> {
        use vulkanalia::vk::DeviceV1_2;
        use vulkanalia::vk::HasBuilder;

        debug_assert!(value <= self.promised(), "nothing would end the wait");
        let semaphores = [self.semaphore];
        let values = [value];
        let info = vk::SemaphoreWaitInfo::builder()
            .semaphores(&semaphores)
            .values(&values);
        // SAFETY: the semaphore is a live timeline semaphore of the device.
        let code = unsafe { self.device.device().wait_semaphores(&info, nanoseconds) }
            .map_err(|code| self.device.error("vkWaitSemaphores", code))?;
        Ok(code != vk::SuccessCode::TIMEOUT)
    }
}

impl Drop for TimelineSemaphore {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        if self.wait(self.promised()).is_err() {
            // A lost device runs nothing any more, so a failed wait here
            // changes nothing.
            let _ = self.device.wait_idle();
        }
        // SAFETY: nothing signals or waits on the semaphore any more.
        unsafe { self.device.device().destroy_semaphore(self.semaphore, None) };
    }
}

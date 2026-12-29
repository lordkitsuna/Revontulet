//! `TimelineSemaphore`: a count that finished GPU work raises, which the host
//! and other GPU work can wait for.

use std::cell::Cell;
use std::rc::Rc;

use vulkanalia::vk;

use crate::gpu_error::GpuError;
use crate::vulkan::video_device::VideoDevice;

pub(crate) struct TimelineSemaphore {
    device: Rc<VideoDevice>,
    semaphore: vk::Semaphore,
    /// The highest value that submitted work will signal.
    promised: Cell<u64>,
}

impl TimelineSemaphore {
    pub(crate) fn new(device: &Rc<VideoDevice>) -> Result<Self, GpuError> {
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
            device: Rc::clone(device),
            semaphore,
            promised: Cell::new(0),
        })
    }

    pub(crate) fn handle(&self) -> vk::Semaphore {
        self.semaphore
    }

    /// The highest value that submitted work will signal; 0 before any.
    pub(crate) fn promised(&self) -> u64 {
        self.promised.get()
    }

    /// Work was submitted that signals `value`.
    pub(crate) fn promise(&self, value: u64) {
        self.promised.set(value);
    }

    /// Waits until the work that signals `value`, and all before it, is done.
    pub(crate) fn wait(&self, value: u64) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_2;
        use vulkanalia::vk::HasBuilder;

        debug_assert!(value <= self.promised.get(), "nothing would end the wait");
        let semaphores = [self.semaphore];
        let values = [value];
        let info = vk::SemaphoreWaitInfo::builder()
            .semaphores(&semaphores)
            .values(&values);
        // Without a limit: the driver resets a hung GPU, which ends the wait
        // with a lost device.
        // SAFETY: the semaphore is a live timeline semaphore of the device.
        unsafe { self.device.device().wait_semaphores(&info, u64::MAX) }
            .map_err(|code| GpuError::vulkan("vkWaitSemaphores", code))?;
        Ok(())
    }
}

impl Drop for TimelineSemaphore {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        if self.wait(self.promised.get()).is_err() {
            // A lost device runs nothing any more, so a failed wait here
            // changes nothing.
            let _ = self.device.wait_idle();
        }
        // SAFETY: nothing signals or waits on the semaphore any more.
        unsafe { self.device.device().destroy_semaphore(self.semaphore, None) };
    }
}

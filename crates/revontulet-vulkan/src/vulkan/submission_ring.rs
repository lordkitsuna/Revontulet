//! `SubmissionRing`: several command buffers in turn on one queue, so that new
//! work can be recorded while the GPU still runs earlier work.

use std::sync::Arc;

use vulkanalia::vk;
use vulkanalia::vk::Handle;

use crate::gpu_error::GpuError;
use crate::vulkan::timeline_semaphore::TimelineSemaphore;
use crate::vulkan::video_device::Queue;
use crate::vulkan::video_device::VideoDevice;

/// How many submissions of a decoder may be waiting or running. More only adds
/// memory: it is never idle with a few pictures queued.
pub(crate) const RING_SIZE: usize = 4;

/// Work that has to be done before a submission starts.
#[derive(Clone, Copy)]
pub(crate) struct WaitFor<'semaphore> {
    pub(crate) semaphore: &'semaphore TimelineSemaphore,
    /// 0 waits for nothing.
    pub(crate) value: u64,
}

/// Some command buffers on one queue, used in turn. Their work
/// starts in the order it is submitted.
pub(crate) struct SubmissionRing {
    device: Arc<VideoDevice>,
    queue: Queue,
    entries: Vec<RingEntry>,
    /// The entry used next.
    next: usize,
    /// Each submission signals the next higher value.
    done: Arc<TimelineSemaphore>,
}

struct RingEntry {
    pool: vk::CommandPool,
    buffer: vk::CommandBuffer,
    /// What `done` reaches when the entry's last submission is finished.
    busy_until: u64,
}

impl SubmissionRing {
    /// `size` is how many submissions may be waiting or running.
    pub(crate) fn new(
        device: &Arc<VideoDevice>,
        queue: Queue,
        size: usize,
    ) -> Result<Self, GpuError> {
        let mut this = Self {
            device: Arc::clone(device),
            queue,
            entries: Vec::with_capacity(size),
            next: 0,
            done: Arc::new(TimelineSemaphore::new(device)?),
        };
        for _ in 0..size {
            this.add_entry()?;
        }
        Ok(this)
    }

    fn add_entry(&mut self) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::HasBuilder;

        let raw = self.device.device();
        let pool_info = vk::CommandPoolCreateInfo::builder().queue_family_index(self.queue.family);
        // SAFETY: the family has a queue on this device.
        let pool = unsafe { raw.create_command_pool(&pool_info, None) }
            .map_err(|code| GpuError::vulkan("vkCreateCommandPool", code))?;
        self.entries.push(RingEntry {
            pool,
            buffer: vk::CommandBuffer::null(),
            busy_until: 0,
        });
        let buffer_info = vk::CommandBufferAllocateInfo::builder()
            .command_pool(pool)
            .level(vk::CommandBufferLevel::PRIMARY)
            .command_buffer_count(1);
        // SAFETY: `pool` was just made.
        let buffers = unsafe { raw.allocate_command_buffers(&buffer_info) }
            .map_err(|code| GpuError::vulkan("vkAllocateCommandBuffers", code))?;
        if let Some(entry) = self.entries.last_mut() {
            entry.buffer = buffers[0];
        }
        Ok(())
    }

    /// Signalled by every submission.
    pub(crate) fn done(&self) -> &Arc<TimelineSemaphore> {
        &self.done
    }

    /// Waits until the next entry's last submission is finished, so that what
    /// it used can be written again, and returns the entry's number.
    pub(crate) fn wait_for_entry(&self) -> Result<usize, GpuError> {
        self.done.wait(self.entries[self.next].busy_until)?;
        Ok(self.next)
    }

    /// Starts recording into the next entry's command buffer.
    pub(crate) fn begin(&mut self) -> Result<vk::CommandBuffer, GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::HasBuilder;

        let entry = &self.entries[self.wait_for_entry()?];
        let raw = self.device.device();
        let info = vk::CommandBufferBeginInfo::builder()
            .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        // SAFETY: the entry's last submission was waited for, so nothing in
        // its pool is pending.
        unsafe {
            raw.reset_command_pool(entry.pool, vk::CommandPoolResetFlags::empty())
                .map_err(|code| GpuError::vulkan("vkResetCommandPool", code))?;
            raw.begin_command_buffer(entry.buffer, &info)
                .map_err(|code| GpuError::vulkan("vkBeginCommandBuffer", code))?;
        }
        Ok(entry.buffer)
    }

    /// Ends recording and submits, to run after `wait`. Returns the value that
    /// [`done`](Self::done) reaches when the work is finished.
    pub(crate) fn submit(&mut self, wait: WaitFor<'_>) -> Result<u64, GpuError> {
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::DeviceV1_3;
        use vulkanalia::vk::HasBuilder;

        let entry = &mut self.entries[self.next];
        let value = self.done.promised() + 1;
        let everything = vk::PipelineStageFlags2::ALL_COMMANDS;
        let waits = [vk::SemaphoreSubmitInfo::builder()
            .semaphore(wait.semaphore.handle())
            .value(wait.value)
            .stage_mask(everything)];
        let signals = [vk::SemaphoreSubmitInfo::builder()
            .semaphore(self.done.handle())
            .value(value)
            .stage_mask(everything)];
        let buffers = [vk::CommandBufferSubmitInfo::builder().command_buffer(entry.buffer)];
        let submit = vk::SubmitInfo2::builder()
            .wait_semaphore_infos(&waits)
            .command_buffer_infos(&buffers)
            .signal_semaphore_infos(&signals);
        let raw = self.device.device();
        let _queues = self.device.lock_queues();
        // SAFETY: the buffer is recording (from `begin`); its pool belongs to
        // the queue's family; no other thread uses a queue while `_queues` is
        // held; the value rises with each submission; both
        // semaphores are waited for before they are destroyed.
        unsafe {
            raw.end_command_buffer(entry.buffer)
                .map_err(|code| GpuError::vulkan("vkEndCommandBuffer", code))?;
            raw.queue_submit2(self.queue.handle, &[submit], vk::Fence::null())
                .map_err(|code| self.device.error("vkQueueSubmit2", code))?;
        }
        self.done.promise(value);
        entry.busy_until = value;
        self.next = (self.next + 1) % self.entries.len();
        Ok(value)
    }

    /// Waits until everything submitted is finished.
    pub(crate) fn wait_for_all(&self) -> Result<(), GpuError> {
        self.done.wait(self.done.promised())
    }
}

impl Drop for SubmissionRing {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        if self.wait_for_all().is_err() {
            // A lost device runs nothing any more, so a failed wait here
            // changes nothing.
            let _ = self.device.wait_idle();
        }
        let raw = self.device.device();
        for entry in &self.entries {
            // SAFETY: every submission was waited for; destroying the pool
            // frees its buffer.
            unsafe { raw.destroy_command_pool(entry.pool, None) };
        }
    }
}

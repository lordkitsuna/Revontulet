//! Memory that shaders and the host use, taken from pools and given back.

use std::sync::Arc;

use crate::gpu_error::GpuError;
use crate::vulkan::gpu_buffer::GpuBuffer;
use crate::vulkan::memory_block::MemoryBlock;
use crate::vulkan::memory_pool::HasSize;
use crate::vulkan::memory_pool::MemoryPool;
use crate::vulkan::timeline_semaphore::TimelineSemaphore;
use crate::vulkan::video_device::VideoDevice;

/// Memory on the GPU. The commands that use it keep it alive until the GPU is
/// done with them, so it can be dropped at any time.
pub struct GpuMemory {
    /// Only gone while it is dropped.
    block: Option<MemoryBlock>,
    pool: Arc<MemoryPool<MemoryBlock>>,
}

/// Bytes on their way to the GPU.
pub struct Upload {
    /// Only gone while it is dropped.
    buffer: Option<GpuBuffer>,
    pool: Arc<MemoryPool<GpuBuffer>>,
    size: usize,
}

/// Bytes on their way from the GPU.
pub struct Download {
    /// Only gone while it is dropped.
    buffer: Option<GpuBuffer>,
    pool: Arc<MemoryPool<GpuBuffer>>,
    size: usize,
    done: Arc<TimelineSemaphore>,
    /// What `done` reaches when the bytes have arrived.
    arrived: u64,
}

const HELD: &str = "it is there until it is dropped";

impl HasSize for MemoryBlock {
    fn size(&self) -> usize {
        self.size()
    }
}

impl HasSize for GpuBuffer {
    fn size(&self) -> usize {
        self.size()
    }
}

impl GpuMemory {
    /// `block` is not used by anyone, and `pool` gets it back.
    pub(crate) fn new(block: MemoryBlock, pool: &Arc<MemoryPool<MemoryBlock>>) -> Self {
        Self {
            block: Some(block),
            pool: Arc::clone(pool),
        }
    }

    pub(crate) fn block(&self) -> &MemoryBlock {
        self.block.as_ref().expect(HELD)
    }

    /// How many bytes there are, which may be more than asked for.
    #[must_use]
    pub fn size(&self) -> usize {
        self.block().size()
    }

    /// The device that the memory belongs to.
    #[must_use]
    pub fn device(&self) -> &Arc<VideoDevice> {
        self.block().device()
    }
}

impl Drop for GpuMemory {
    fn drop(&mut self) {
        // Commands hold what they use, so the GPU is done with it.
        if let Some(block) = self.block.take() {
            self.pool.give_back(block);
        }
    }
}

impl Upload {
    /// `buffer` is not used by anyone, and `pool` gets it back.
    pub(crate) fn new(buffer: GpuBuffer, pool: &Arc<MemoryPool<GpuBuffer>>, size: usize) -> Self {
        Self {
            buffer: Some(buffer),
            pool: Arc::clone(pool),
            size,
        }
    }

    /// The bytes, to write. They hold leftovers at first.
    ///
    /// # Panics
    /// Never.
    pub fn bytes_mut(&mut self) -> &mut [u8] {
        let buffer = self.buffer.as_mut().expect(HELD);
        // SAFETY: the pool only holds buffers that the GPU is done with, and
        // submitting an upload takes it away from its owner.
        let bytes = unsafe { buffer.bytes_mut() };
        &mut bytes[..self.size]
    }

    pub(crate) fn buffer(&self) -> &GpuBuffer {
        self.buffer.as_ref().expect(HELD)
    }

    pub(crate) fn size(&self) -> usize {
        self.size
    }
}

impl Drop for Upload {
    fn drop(&mut self) {
        // Submissions hold their uploads until the GPU is done with them.
        if let Some(buffer) = self.buffer.take() {
            self.pool.give_back(buffer);
        }
    }
}

impl Download {
    /// The work that raises `done` to `arrived` fills `buffer`. Nobody else
    /// uses it, and `pool` gets it back.
    pub(crate) fn new(
        buffer: GpuBuffer,
        pool: &Arc<MemoryPool<GpuBuffer>>,
        size: usize,
        done: &Arc<TimelineSemaphore>,
        arrived: u64,
    ) -> Self {
        Self {
            buffer: Some(buffer),
            pool: Arc::clone(pool),
            size,
            done: Arc::clone(done),
            arrived,
        }
    }

    /// Waits for the bytes.
    ///
    /// # Errors
    /// The GPU was reset.
    ///
    /// # Panics
    /// Never.
    pub fn wait(&self) -> Result<&[u8], GpuError> {
        self.done.wait(self.arrived)?;
        let buffer = self.buffer.as_ref().expect(HELD);
        // SAFETY: the only work that writes the buffer was waited for.
        let bytes = unsafe { buffer.bytes() };
        Ok(&bytes[..self.size])
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        // After a failed wait the device is lost and writes nothing any more,
        // but its memory is of no use to others either.
        let is_done = self.done.wait(self.arrived).is_ok();
        if let Some(buffer) = self.buffer.take()
            && is_done
        {
            self.pool.give_back(buffer);
        }
    }
}

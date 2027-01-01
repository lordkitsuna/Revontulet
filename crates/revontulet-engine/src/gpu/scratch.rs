//! `Scratch`: memory for the pictures between passes, used by frame after frame.

use std::sync::Arc;

use revontulet_api::Result;
use revontulet_api::internals::GpuSamples;
use revontulet_api::internals::MemoryUse;
use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::GpuMemory;

use crate::gpu::failure::failed;

/// How many bytes are kept besides as many as the largest frame so far has used.
///
/// Filters take turns, so memory that one gives up is soon needed again. Giving it up does not even
/// free it: that has to wait for the GPU, and a slow filter is many frames behind. Each of those
/// would hold memory of its own.
const KEPT: usize = 512 << 20;

/// Memory that no frame uses right now.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Those used longest ago come first.
    free: Vec<Arc<GpuMemory>>,
    /// The most bytes that one frame has used.
    largest: usize,
    /// Counts them.
    counted: Option<GpuSamples>,
}

impl Scratch {
    /// At least `size` bytes, with leftovers in them.
    pub(crate) fn take(&mut self, queue: &ComputeQueue, size: usize) -> Result<Arc<GpuMemory>> {
        match take_fitting(&mut self.free, size) {
            Some(memory) => Ok(memory),
            None => queue
                .allocate(size)
                .map(Arc::new)
                .map_err(|error| failed(&error)),
        }
    }

    /// Takes back what a frame used, once its work is submitted or has failed. `memory_use`
    /// counts all that is kept.
    pub(crate) fn give_back(&mut self, used: Vec<Arc<GpuMemory>>, memory_use: &Arc<MemoryUse>) {
        if used.is_empty() {
            return;
        }
        let bytes = |memory: &[Arc<GpuMemory>]| memory.iter().map(|memory| memory.size()).sum();
        self.largest = self.largest.max(bytes(&used));
        self.free.extend(used);
        let mut size: usize = bytes(&self.free);
        while size > self.largest.saturating_add(KEPT) {
            size -= self.free.remove(0).size();
        }
        // First the old count goes, so that nothing counts twice.
        self.counted = None;
        self.counted = Some(GpuSamples::new(Arc::new(()), size, memory_use));
    }
}

/// Takes the smallest of `free` that has at least `size` bytes, but not many more. A larger one
/// may be needed for a larger picture.
fn take_fitting(free: &mut Vec<Arc<GpuMemory>>, size: usize) -> Option<Arc<GpuMemory>> {
    // The queue hands out memory that is this much too large, too.
    let fitting = size..=size.saturating_add(size / 4);
    let sizes = free.iter().map(|memory| memory.size()).enumerate();
    let (place, _) = sizes
        .filter(|(_, size)| fitting.contains(size))
        .min_by_key(|&(_, size)| size)?;
    Some(free.remove(place))
}

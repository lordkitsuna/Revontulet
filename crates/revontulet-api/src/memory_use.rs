//! Counts the bytes of living frames.

use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

/// The bytes that the frames of one render take. Each frame is counted from
/// its creation until its last owner drops it, wherever that is.
#[derive(Debug, Default)]
pub struct MemoryUse {
    live: AtomicUsize,
    peak: AtomicUsize,
}

impl MemoryUse {
    /// Bytes of the frames alive now.
    #[must_use]
    pub fn live(&self) -> usize {
        self.live.load(Ordering::Relaxed)
    }

    /// The most bytes that were ever alive at once.
    #[must_use]
    pub fn peak(&self) -> usize {
        self.peak.load(Ordering::Relaxed)
    }
}

/// One frame's share of a [`MemoryUse`], given back on drop.
#[derive(Debug)]
pub(crate) struct Allocation {
    // Shared by every frame of a render, which may outlive the render.
    memory: Arc<MemoryUse>,
    bytes: usize,
}

impl Allocation {
    pub(crate) fn new(memory: &Arc<MemoryUse>, bytes: usize) -> Self {
        let before = memory.live.fetch_add(bytes, Ordering::Relaxed);
        memory.peak.fetch_max(before + bytes, Ordering::Relaxed);
        Self {
            memory: Arc::clone(memory),
            bytes,
        }
    }
}

impl Clone for Allocation {
    /// A copied frame takes its own memory.
    fn clone(&self) -> Self {
        Self::new(&self.memory, self.bytes)
    }
}

impl Drop for Allocation {
    fn drop(&mut self) {
        self.memory.live.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

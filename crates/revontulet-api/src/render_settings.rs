//! How a script wants its output rendered.

use std::num::NonZeroUsize;

/// How to render. These change speed and memory use, not the output, except that
/// [`gpu`](Self::gpu) may change samples by a rounding step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderSettings {
    /// How many frames to work on at once. `None` uses every processor.
    pub threads: Option<NonZeroUsize>,
    /// Bytes that all frames together may take before no new output frame is
    /// started. Frames already started may go over it.
    pub memory_budget: usize,
    /// The same for the GPU's memory. The pictures that filters use between
    /// passes count as well, but not what decoders need, nor up to 512 MiB that
    /// are kept for the next frames. If they alone go over it, one output frame is made
    /// at a time.
    pub gpu_memory_budget: usize,
    /// Whether to keep frames that may be needed again.
    pub cache: CacheMode,
    /// Whether filters work on the GPU.
    pub gpu: GpuUse,
}

/// Whether filters that can work on a GPU do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum GpuUse {
    /// If there is a GPU that can.
    #[default]
    Auto,
    /// Never. The CPU does it all.
    Off,
    /// Yes. It is an error if a filter can, but there is no GPU for it.
    Required,
}

/// Whether to keep frames that may be needed again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CacheMode {
    /// Keep them while the memory budget allows.
    /// Some hundred small ones, of up to 1 KiB, are kept anyway.
    #[default]
    On,
    /// Make them again each time. Slow; useful for testing filters.
    Off,
}

impl Default for RenderSettings {
    /// Every processor, 2 GiB of either memory, cache on, the GPU if there is
    /// one.
    fn default() -> Self {
        Self {
            threads: None,
            memory_budget: 2_147_483_648,
            gpu_memory_budget: 2_147_483_648,
            cache: CacheMode::On,
            gpu: GpuUse::Auto,
        }
    }
}

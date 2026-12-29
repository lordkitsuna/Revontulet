//! How a script wants its output rendered.

use std::num::NonZeroUsize;

/// How to render. None of these change the output, only speed and memory use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RenderSettings {
    /// How many frames to work on at once. `None` uses every processor.
    pub threads: Option<NonZeroUsize>,
    /// Bytes that all frames together may take before no new output frame is
    /// started. Frames already started may go over it.
    pub memory_budget: usize,
    /// Whether to keep frames that may be needed again.
    pub cache: CacheMode,
}

/// Whether to keep frames that may be needed again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CacheMode {
    /// Keep them while the memory budget allows.
    #[default]
    On,
    /// Make them again each time. Slow; useful for testing filters.
    Off,
}

impl Default for RenderSettings {
    /// Every processor, 2 GiB, cache on.
    fn default() -> Self {
        Self {
            threads: None,
            memory_budget: 2_147_483_648,
            cache: CacheMode::On,
        }
    }
}

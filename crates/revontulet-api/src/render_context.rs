//! What a filter needs besides its inputs.

use std::sync::Arc;

use crate::ClipInfo;
use crate::Frame;
use crate::FrameMut;
use crate::FrameProperties;
use crate::memory_use::MemoryUse;

/// Makes new frames in the filter's output format.
#[derive(Debug)]
pub struct RenderContext<'info> {
    output: &'info ClipInfo,
    memory: &'info Arc<MemoryUse>,
    /// Counts frames on the GPU, if they are welcome.
    gpu_memory: Option<&'info Arc<MemoryUse>>,
}

impl<'info> RenderContext<'info> {
    /// A blank frame with default properties. Every sample is zero.
    #[must_use]
    pub fn new_frame(&self) -> FrameMut {
        self.blank(FrameProperties::default())
    }

    /// A blank frame with the properties of `source`. Every sample is zero,
    /// and the format and size are the filter's own, not those of `source`.
    #[must_use]
    pub fn new_frame_like(&self, source: &Frame) -> FrameMut {
        self.blank(source.properties().clone())
    }

    fn blank(&self, properties: FrameProperties) -> FrameMut {
        FrameMut::new(self.output.shape(), properties, self.memory)
    }

    pub(crate) fn new(
        output: &'info ClipInfo,
        memory: &'info Arc<MemoryUse>,
        gpu_memory: Option<&'info Arc<MemoryUse>>,
    ) -> Self {
        Self {
            output,
            memory,
            gpu_memory,
        }
    }

    pub(crate) fn gpu_memory(&self) -> Option<&'info Arc<MemoryUse>> {
        self.gpu_memory
    }
}

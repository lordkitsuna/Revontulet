//! What a filter needs besides its inputs.

use crate::ClipInfo;
use crate::Frame;
use crate::FrameMut;
use crate::FrameProperties;

/// Makes new frames in the filter's output format.
#[derive(Debug)]
pub struct RenderContext<'info> {
    output: &'info ClipInfo,
}

impl<'info> RenderContext<'info> {
    /// A blank frame with default properties. Every sample is zero.
    #[must_use]
    pub fn new_frame(&self) -> FrameMut {
        FrameMut::new(self.output.shape(), FrameProperties::default())
    }

    /// A blank frame with the properties of `source`. Every sample is zero,
    /// and the format and size are the filter's own, not those of `source`.
    #[must_use]
    pub fn new_frame_like(&self, source: &Frame) -> FrameMut {
        FrameMut::new(self.output.shape(), source.properties().clone())
    }

    pub(crate) fn new(output: &'info ClipInfo) -> Self {
        Self { output }
    }
}

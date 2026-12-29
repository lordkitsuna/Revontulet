//! The trait every plugin implements.

use crate::ClipInfo;
use crate::Frame;
use crate::GpuFilter;
use crate::Inputs;
use crate::RenderContext;
use crate::Requests;
use crate::Result;

/// A filter: makes output frames from input frames.
///
/// The engine may call one filter for several frames at the same time and in
/// any order. A filter must not depend on the order, and the same frame number
/// must always give the same result.
pub trait Filter: Send + Sync + 'static {
    /// Shown in errors, logs and profiles. Read once, when the clip is made.
    fn name(&self) -> &'static str;

    /// The format, size and length of the output. Read once, when the clip is
    /// made.
    fn output(&self) -> &ClipInfo;

    /// Lists the input frames that output frame `n` needs.
    fn request(&self, n: usize, requests: &mut Requests);

    /// Asks for more frames after seeing the first ones. Rarely needed.
    /// Called exactly once per render, when every frame from `request` is
    /// ready. Asking again for a ready frame does nothing. When the filter works
    /// on the GPU, the frames have properties but no samples.
    ///
    /// # Errors
    /// Whatever stops the filter from deciding what it needs.
    fn request_more(&self, _n: usize, _ready: &Inputs, _requests: &mut Requests) -> Result<()> {
        Ok(())
    }

    /// Makes output frame `n`. Must give the same result every time.
    ///
    /// # Errors
    /// Whatever stops the filter from making the frame.
    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame>;

    /// The way this filter works on a GPU, if it has one. The engine prefers it
    /// where there is a GPU, and uses [`render`](Self::render) elsewhere. Which
    /// it is stays the same for a whole render, so the answer must not change.
    fn gpu(&self) -> Option<&dyn GpuFilter> {
        None
    }
}

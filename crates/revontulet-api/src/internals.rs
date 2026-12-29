//! For `revontulet-engine` only: how the engine drives a filter.
//!
//! Hidden from the documentation and outside every stability promise. Scripts
//! and plugins must not use it (docs/decisions/0003).

use std::sync::Arc;

use crate::Clip;
use crate::ClipInfo;
use crate::Error;
use crate::Filter;
use crate::Frame;
use crate::Inputs;
use crate::RenderContext;
use crate::Requests;
use crate::Result;
use crate::Source;
use crate::clip;

pub use crate::memory_use::MemoryUse;

/// What makes the frames of a clip.
#[derive(Clone, Copy)]
pub enum Maker<'clip> {
    /// Makes them from other clips.
    Filter(&'clip dyn Filter),
    /// Reads them from elsewhere.
    Source(&'clip dyn Source),
}

/// One input frame that a filter needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameRequest {
    /// Position in the filter's list of inputs.
    pub input: usize,
    /// Frame number in that input.
    pub frame: usize,
}

/// The name of the filter or source that makes `clip`.
#[must_use]
pub fn name(clip: &Clip) -> &'static str {
    clip.name()
}

/// The filter or source that makes `clip`.
#[must_use]
pub fn maker(clip: &Clip) -> Maker<'_> {
    match clip.maker() {
        clip::Maker::Filter(filter) => Maker::Filter(filter.as_ref()),
        clip::Maker::Source(source) => Maker::Source(source.as_ref()),
    }
}

/// The clips that the filter of `clip` reads.
#[must_use]
pub fn inputs(clip: &Clip) -> &[Clip] {
    clip.inputs()
}

/// The same number for every copy of one clip, and different for other clips
/// that exist at the same time.
#[must_use]
pub fn node_id(clip: &Clip) -> usize {
    clip.node_id()
}

/// Remembers that the filter of `clip` panicked, so its state may be damaged.
/// Only the first panic is kept.
pub fn record_panic(clip: &Clip, error: Error) {
    clip.record_panic(error);
}

/// The error of the first panic of this clip's filter, in any render.
#[must_use]
pub fn recorded_panic(clip: &Clip) -> Option<&Error> {
    clip.recorded_panic()
}

/// An empty request list for the filter of `clip`.
#[must_use]
pub fn new_requests(clip: &Clip) -> Requests {
    Requests::new(clip.inputs())
}

/// The frames asked for, each listed once.
///
/// # Errors
/// The first wrong request, if there was one.
pub fn into_frame_requests(requests: Requests) -> Result<Vec<FrameRequest>> {
    requests.into_result()
}

/// No ready frames yet, for the filter of `clip`.
#[must_use]
pub fn new_inputs(clip: &Clip) -> Inputs {
    Inputs::new(clip.inputs())
}

/// Adds a ready frame.
pub fn insert(inputs: &mut Inputs, request: FrameRequest, frame: Frame) {
    inputs.insert(request, frame);
}

/// Whether this frame is ready.
#[must_use]
pub fn contains(inputs: &Inputs, request: FrameRequest) -> bool {
    inputs.contains(request)
}

/// A context for a filter whose output is `output`, which must be valid. New
/// frames are counted in `memory`.
#[must_use]
pub fn new_render_context<'info>(
    output: &'info ClipInfo,
    memory: &'info Arc<MemoryUse>,
) -> RenderContext<'info> {
    RenderContext::new(output, memory)
}

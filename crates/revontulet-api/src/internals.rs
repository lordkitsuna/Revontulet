//! For `revontulet-engine` only: how the engine drives a filter.
//!
//! Hidden from the documentation and outside every stability promise. Scripts
//! and plugins must not use it (docs/decisions/0003).

use crate::Clip;
use crate::ClipInfo;
use crate::Filter;
use crate::Frame;
use crate::Inputs;
use crate::RenderContext;
use crate::Requests;
use crate::Result;

/// One input frame that a filter needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FrameRequest {
    /// Position in the filter's list of inputs.
    pub input: usize,
    /// Frame number in that input.
    pub frame: usize,
}

/// The name of the filter that makes `clip`.
#[must_use]
pub fn name(clip: &Clip) -> &'static str {
    clip.name()
}

/// The filter that makes `clip`.
#[must_use]
pub fn filter(clip: &Clip) -> &dyn Filter {
    clip.filter()
}

/// The clips that the filter of `clip` reads.
#[must_use]
pub fn inputs(clip: &Clip) -> &[Clip] {
    clip.inputs()
}

/// Whether both are the same node of the graph.
#[must_use]
pub fn is_same_node(left: &Clip, right: &Clip) -> bool {
    left.is_same_node(right)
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

/// A context for a filter whose output is `output`, which must be valid.
#[must_use]
pub fn new_render_context(output: &ClipInfo) -> RenderContext<'_> {
    RenderContext::new(output)
}

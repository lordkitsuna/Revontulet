//! For `revontulet-engine`, and for sources that decode on the GPU: how the
//! engine drives a filter.
//!
//! Hidden from the documentation and outside every stability promise. Scripts
//! and plugins must not use it (docs/decisions/0003).

use std::sync::Arc;

use crate::Clip;
use crate::ClipInfo;
use crate::Error;
use crate::Filter;
use crate::Frame;
use crate::FrameMut;
use crate::FrameProperties;
use crate::FrameShape;
use crate::GpuInputs;
use crate::GpuPass;
use crate::GpuShader;
use crate::GpuWork;
use crate::Inputs;
use crate::RenderContext;
use crate::Requests;
use crate::Result;
use crate::Source;
use crate::clip;

pub use crate::frame::GpuSamples;
pub use crate::gpu_shader::Declared;
pub use crate::gpu_shader::DeclaredSource;
pub use crate::gpu_work::PicturePlace;
pub use crate::gpu_work::ScratchShape;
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
pub fn name(clip: &Clip) -> &str {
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

/// The same frames with their properties, but without samples.
#[must_use]
pub fn without_samples(inputs: &Inputs) -> Inputs {
    inputs.without_samples()
}

/// All ready frames.
pub fn frames(inputs: &Inputs) -> impl Iterator<Item = &Frame> {
    inputs.frames()
}

/// Whether this frame is ready.
#[must_use]
pub fn contains(inputs: &Inputs, request: FrameRequest) -> bool {
    inputs.contains(request)
}

/// A context for a filter whose output is `output`, which must be valid. New
/// frames are counted in `memory`, and those on the GPU in `gpu_memory`. Without
/// that, frames have to be in main memory.
#[must_use]
pub fn new_render_context<'info>(
    output: &'info ClipInfo,
    memory: &'info Arc<MemoryUse>,
    gpu_memory: Option<&'info Arc<MemoryUse>>,
) -> RenderContext<'info> {
    RenderContext::new(output, memory, gpu_memory)
}

/// Where to count a frame on the GPU. `None` if it has to be in main memory.
#[must_use]
pub fn gpu_memory<'info>(context: &RenderContext<'info>) -> Option<&'info Arc<MemoryUse>> {
    context.gpu_memory()
}

/// A finished frame whose samples are only on the GPU.
#[must_use]
pub fn new_gpu_frame(shape: FrameShape, properties: FrameProperties, samples: GpuSamples) -> Frame {
    Frame::on_gpu(shape, properties, samples)
}

/// The frame's samples on the GPU, if they are there.
#[must_use]
pub fn gpu_samples(frame: &Frame) -> Option<&GpuSamples> {
    frame.gpu_samples()
}

/// Adds a copy on the GPU to a frame. Does nothing if it has one.
pub fn add_gpu_samples(frame: &Frame, samples: GpuSamples) {
    frame.add_gpu_samples(samples);
}

/// Whether the frame's samples are in main memory.
#[must_use]
pub fn is_in_main_memory(frame: &Frame) -> bool {
    frame.is_in_main_memory()
}

/// The same frame without its samples on the GPU.
#[must_use]
pub fn in_main_memory_only(frame: &Frame) -> Frame {
    frame.in_main_memory_only()
}

/// Adds a copy in main memory to a frame. Does nothing if it has one.
pub fn add_main_samples(frame: &Frame, copy: FrameMut) {
    frame.add_main_samples(copy);
}

/// What a GPU filter reads.
#[must_use]
pub fn new_gpu_inputs(inputs: &Inputs) -> GpuInputs<'_> {
    GpuInputs::new(inputs)
}

/// What a GPU filter wants done.
#[derive(Debug)]
pub struct WorkParts {
    /// The output frame's properties.
    pub properties: FrameProperties,
    /// A frame with the same samples. Then there is nothing else to do.
    pub same: Option<Frame>,
    /// The pictures between passes.
    pub scratch: Vec<ScratchShape>,
    /// What to run, in order.
    pub passes: Vec<GpuPass>,
}

/// Takes work apart.
#[must_use]
pub fn work_parts(work: GpuWork) -> WorkParts {
    WorkParts {
        properties: work.properties,
        same: work.same,
        scratch: work.scratch,
        passes: work.passes,
    }
}

/// A blank frame in main memory, counted in `memory`. `shape` must come from a
/// valid clip.
#[must_use]
pub fn new_frame(shape: FrameShape, memory: &Arc<MemoryUse>) -> FrameMut {
    FrameMut::new(shape, FrameProperties::default(), memory)
}

/// What a shader consists of.
#[must_use]
pub fn declared(shader: &GpuShader) -> &Declared {
    &shader.declared
}

/// The shader of a pass.
#[must_use]
pub fn shader(pass: &GpuPass) -> &GpuShader {
    &pass.shader
}

/// The picture that a pass writes.
#[must_use]
pub fn target(pass: &GpuPass) -> &PicturePlace {
    &pass.target.place
}

/// The pictures that a pass reads.
pub fn sources(pass: &GpuPass) -> impl Iterator<Item = &PicturePlace> {
    pass.sources.iter().map(|picture| &picture.place)
}

/// The numbers of a pass.
#[must_use]
pub fn numbers(pass: &GpuPass) -> &[f32] {
    &pass.numbers
}

/// How often the shader of a pass reads something for one sample.
#[must_use]
pub fn reads_per_sample(pass: &GpuPass) -> usize {
    pass.reads_per_sample
}

/// The tables of a pass.
#[must_use]
pub fn tables(pass: &GpuPass) -> &[Arc<[f32]>] {
    &pass.tables
}

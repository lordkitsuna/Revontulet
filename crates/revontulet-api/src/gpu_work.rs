//! What the GPU has to do to make one frame.

use std::sync::Arc;

use crate::Frame;
use crate::FrameProperties;
use crate::GpuFrame;
use crate::GpuShader;

/// What the GPU has to do to make one output frame.
///
/// ```
/// use revontulet_api::GpuInputs;
/// use revontulet_api::GpuPass;
/// use revontulet_api::GpuShader;
/// use revontulet_api::GpuWork;
/// use revontulet_api::Result;
///
/// /// Makes the first plane brighter.
/// fn brighten(shader: &GpuShader, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
///     let frame = inputs.get(0, n)?;
///     let mut work = GpuWork::new(frame.properties().clone());
///     work.run(GpuPass::new(shader, &GpuWork::output(0)).read(&frame.plane(0)).number(16.0));
///     Ok(work)
/// }
///
/// let shader = GpuShader::new(
///     "fn pixel(at: vec2<i32>) -> f32 { return source(at) + amount(); }",
/// )
/// .source("source")
/// .number("amount");
/// ```
#[derive(Debug)]
pub struct GpuWork {
    pub(crate) properties: FrameProperties,
    /// A frame with the same samples. Then there are no passes.
    pub(crate) same: Option<Frame>,
    pub(crate) scratch: Vec<ScratchShape>,
    pub(crate) passes: Vec<GpuPass>,
}

/// The size of a picture between two passes.
#[derive(Clone, Copy, Debug)]
pub struct ScratchShape {
    /// Samples in a row.
    pub width: usize,
    /// Number of rows.
    pub height: usize,
    /// Whether each sample is four floats instead of one.
    pub is_vector: bool,
}

/// A grid of samples that shaders read or write: one plane of a frame, or a
/// picture that only exists between two passes.
#[derive(Clone, Debug)]
pub struct GpuPicture {
    pub(crate) place: PicturePlace,
}

/// Where the samples of a picture are.
#[derive(Clone, Debug)]
pub enum PicturePlace {
    /// A plane of a finished frame.
    Input {
        /// The frame.
        frame: Frame,
        /// The plane's number.
        plane: usize,
    },
    /// A plane of the output frame.
    Output(usize),
    /// A picture between two passes.
    Scratch(usize),
}

/// One run of a shader: it makes every sample of one picture.
#[derive(Clone, Debug)]
pub struct GpuPass {
    pub(crate) shader: GpuShader,
    pub(crate) target: GpuPicture,
    pub(crate) sources: Vec<GpuPicture>,
    pub(crate) numbers: Vec<f32>,
    // Shared because a table is often the same for every frame.
    pub(crate) tables: Vec<Arc<[f32]>>,
    pub(crate) reads_per_sample: usize,
}

impl GpuWork {
    /// Work that makes a new frame with these properties, in the filter's
    /// output format. Passes have to write every plane of it.
    #[must_use]
    pub fn new(properties: FrameProperties) -> Self {
        Self {
            properties,
            same: None,
            scratch: Vec::new(),
            passes: Vec::new(),
        }
    }

    /// No work: the output has the samples of `frame` and these properties.
    /// Adding a pass to it is an error.
    #[must_use]
    pub fn same(frame: &GpuFrame, properties: FrameProperties) -> Self {
        Self {
            same: Some(frame.frame.clone()),
            ..Self::new(properties)
        }
    }

    /// One plane of the output frame.
    #[must_use]
    pub fn output(plane: usize) -> GpuPicture {
        GpuPicture {
            place: PicturePlace::Output(plane),
        }
    }

    /// A picture of floats that one pass can write and later ones read. It only takes memory from
    /// the first pass that writes it to the last one that uses it.
    pub fn scratch(&mut self, width: usize, height: usize) -> GpuPicture {
        self.add_scratch(width, height, false)
    }

    /// The same with four floats for each sample. Shaders read and write them as
    /// `vec4<f32>`.
    pub fn vector_scratch(&mut self, width: usize, height: usize) -> GpuPicture {
        self.add_scratch(width, height, true)
    }

    /// Adds a pass. It sees what the passes before it have written.
    pub fn run(&mut self, pass: GpuPass) {
        self.passes.push(pass);
    }

    fn add_scratch(&mut self, width: usize, height: usize, is_vector: bool) -> GpuPicture {
        self.scratch.push(ScratchShape {
            width,
            height,
            is_vector,
        });
        GpuPicture {
            place: PicturePlace::Scratch(self.scratch.len() - 1),
        }
    }
}

impl GpuPass {
    /// A run of `shader` that writes `target`. It then needs one
    /// [`read`](Self::read), [`number`](Self::number) or [`table`](Self::table)
    /// for each name that the shader declares, in the same order.
    #[must_use]
    pub fn new(shader: &GpuShader, target: &GpuPicture) -> Self {
        Self {
            shader: shader.clone(),
            target: target.clone(),
            sources: Vec::new(),
            numbers: Vec::new(),
            tables: Vec::new(),
            reads_per_sample: 1,
        }
    }

    /// The picture for the shader's next source. It cannot be the target.
    #[must_use]
    pub fn read(mut self, picture: &GpuPicture) -> Self {
        self.sources.push(picture.clone());
        self
    }

    /// The value for the shader's next number.
    #[must_use]
    pub fn number(mut self, value: f32) -> Self {
        self.numbers.push(value);
        self
    }

    /// About how often the shader reads a source or a table for one sample, on average. It only
    /// needs stating if that is hundreds of times or more, as for a neural network.
    ///
    /// The result stays the same. But drivers stop a program whose work keeps the GPU busy for
    /// seconds, and other programs wait meanwhile. So a pass that takes long is run in parts, which
    /// needs an idea of how long it takes.
    #[must_use]
    pub fn reads_per_sample(mut self, count: usize) -> Self {
        self.reads_per_sample = count;
        self
    }

    /// The values for the shader's next table.
    #[must_use]
    pub fn table(mut self, values: &Arc<[f32]>) -> Self {
        self.tables.push(Arc::clone(values));
        self
    }
}

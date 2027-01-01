//! Filters that work on the GPU.

use crate::Frame;
use crate::FrameProperties;
use crate::FrameShape;
use crate::GpuPicture;
use crate::GpuWork;
use crate::Inputs;
use crate::Result;
use crate::gpu_work::PicturePlace;

/// The way a filter works on a GPU. [`Filter::gpu`](crate::Filter::gpu) offers
/// it to the engine.
///
/// The filter describes the work with shaders, and the engine does the rest:
/// it moves frames, keeps memory and talks to the GPU.
pub trait GpuFilter: Send + Sync {
    /// Says how the GPU makes output frame `n`. The engine calls this instead of
    /// [`Filter::render`](crate::Filter::render), with the frames that the
    /// filter requested. The result must be the same, give or take a rounding
    /// step.
    ///
    /// # Errors
    /// Whatever stops the filter from making the frame.
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork>;

    /// Whether all its work is [`GpuWork::same`], as when it picks frames or
    /// changes their properties. Such a filter takes frames wherever they are,
    /// and is no reason to use a GPU. The answer must not change.
    fn only_passes_frames_on(&self) -> bool {
        false
    }
}

/// The input frames that a filter asked for, on the GPU.
#[derive(Debug)]
pub struct GpuInputs<'inputs> {
    inputs: &'inputs Inputs,
}

/// A finished frame on the GPU. Shaders read its samples; the filter itself
/// only sees what is known about it.
#[derive(Clone, Debug)]
pub struct GpuFrame {
    pub(crate) frame: Frame,
}

impl<'inputs> GpuInputs<'inputs> {
    pub(crate) fn new(inputs: &'inputs Inputs) -> Self {
        Self { inputs }
    }

    /// Frame `frame` of an input.
    ///
    /// # Errors
    /// If there is no such input or frame, or the filter did not request it.
    pub fn get(&self, input: usize, frame: usize) -> Result<GpuFrame> {
        let frame = self.inputs.get(input, frame)?.clone();
        Ok(GpuFrame { frame })
    }

    /// Frame `n + offset`, held to the input's first and last frames.
    ///
    /// # Errors
    /// If there is no such input, or the filter did not request the frame.
    pub fn get_clamped(&self, input: usize, n: usize, offset: isize) -> Result<GpuFrame> {
        let frame = self.inputs.get_clamped(input, n, offset)?.clone();
        Ok(GpuFrame { frame })
    }
}

impl GpuFrame {
    /// The format and size.
    #[must_use]
    pub fn shape(&self) -> FrameShape {
        self.frame.shape()
    }

    /// What is known about the frame besides its samples.
    #[must_use]
    pub fn properties(&self) -> &FrameProperties {
        self.frame.properties()
    }

    /// One plane, for shaders to read. If the frame has no such plane, rendering
    /// fails with an error.
    #[must_use]
    pub fn plane(&self, plane: usize) -> GpuPicture {
        GpuPicture {
            place: PicturePlace::Input {
                frame: self.frame.clone(),
                plane,
            },
        }
    }
}

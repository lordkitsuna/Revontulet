//! `Pictures`: all that the passes for one frame write.

use std::sync::Arc;

use revontulet_api::Error;
use revontulet_api::FrameShape;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::PicturePlace;
use revontulet_api::internals::ScratchShape;
use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::GpuMemory;
use revontulet_vulkan::PlanarMemory;

use crate::gpu::failure::wrong;
use crate::gpu::picture::Picture;
use crate::gpu::scratch::Scratch;
use crate::gpu::transfer;

/// The pictures of one output frame.
pub(crate) struct Pictures {
    pub(crate) output: Vec<Picture>,
    scratch: Vec<Picture>,
    /// Whether a pass has written it. What was never written holds leftovers.
    pub(crate) is_output_written: Vec<bool>,
    is_scratch_written: Vec<bool>,
}

impl Pictures {
    /// The planes of an output frame in `memory`, and the pictures between
    /// passes. Those take their memory from `spare`.
    pub(crate) fn try_new(
        queue: &ComputeQueue,
        shape: FrameShape,
        memory: &PlanarMemory,
        scratch: &[ScratchShape],
        spare: &mut Scratch,
    ) -> Result<Self> {
        let mut output = Vec::new();
        for plane in 0..shape.layout.plane_count() {
            output.push(Picture::of_plane(shape, memory, plane)?);
        }
        let mut made = Vec::with_capacity(scratch.len());
        for shape in scratch {
            made.push(Picture::scratch(queue, shape, spare)?);
        }
        Ok(Self {
            is_output_written: vec![false; output.len()],
            is_scratch_written: vec![false; made.len()],
            output,
            scratch: made,
        })
    }

    /// The memory of the pictures between passes.
    pub(crate) fn into_scratch(self) -> Vec<Arc<GpuMemory>> {
        let scratch = self.scratch.into_iter();
        scratch.map(|picture| picture.range.memory).collect()
    }
    pub(crate) fn source(&self, place: &PicturePlace) -> Result<Picture> {
        let (picture, is_written) = match place {
            PicturePlace::Input { frame, plane } => {
                let samples = internals::gpu_samples(frame).ok_or(Error::OnGpu)?;
                return Picture::of_plane(frame.shape(), transfer::planes(samples)?, *plane);
            }
            PicturePlace::Output(plane) => {
                (self.output.get(*plane), self.is_output_written.get(*plane))
            }
            PicturePlace::Scratch(number) => (
                self.scratch.get(*number),
                self.is_scratch_written.get(*number),
            ),
        };
        match (picture, is_written) {
            (Some(picture), Some(true)) => Ok(picture.clone()),
            (Some(_), _) => Err(wrong("a pass reads a picture that no pass has written")),
            (None, _) => Err(wrong("a pass reads a picture that does not exist")),
        }
    }

    pub(crate) fn target(&mut self, place: &PicturePlace) -> Result<Picture> {
        let (picture, is_written) = match place {
            PicturePlace::Input { .. } => {
                return Err(wrong("a pass writes an input frame"));
            }
            PicturePlace::Output(plane) => (
                self.output.get(*plane),
                self.is_output_written.get_mut(*plane),
            ),
            PicturePlace::Scratch(number) => (
                self.scratch.get(*number),
                self.is_scratch_written.get_mut(*number),
            ),
        };
        let (Some(picture), Some(is_written)) = (picture, is_written) else {
            return Err(wrong("a pass writes a picture that does not exist"));
        };
        *is_written = true;
        Ok(picture.clone())
    }
}

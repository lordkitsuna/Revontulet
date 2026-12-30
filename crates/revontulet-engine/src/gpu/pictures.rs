//! `Pictures`: all that the passes for one frame write.

use std::sync::Arc;

use revontulet_api::Error;
use revontulet_api::FrameShape;
use revontulet_api::GpuPass;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::PicturePlace;
use revontulet_api::internals::ScratchShape;
use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::GpuMemory;
use revontulet_vulkan::PlanarMemory;

use crate::gpu::failure::wrong;
use crate::gpu::picture::Picture;
use crate::gpu::scratch;
use crate::gpu::scratch::Scratch;
use crate::gpu::transfer;

/// The pictures of one output frame.
///
/// Those between passes share memory: each gets it when a pass writes it first, and hands it on
/// after the last pass that uses it. The passes run in their order, one after the other.
pub(crate) struct Pictures<'run> {
    queue: &'run ComputeQueue,
    spare: &'run mut Scratch,
    output: Vec<OutputPicture>,
    scratch: Vec<ScratchPicture>,
    /// Memory whose pictures are not needed any more.
    free: Vec<Arc<GpuMemory>>,
}

struct OutputPicture {
    picture: Picture,
    /// What was never written holds leftovers.
    is_written: bool,
}

struct ScratchPicture {
    shape: ScratchShape,
    /// The number of the last pass that reads or writes it. `None` if none does.
    last_use: Option<usize>,
    /// Set while it holds something.
    picture: Option<Picture>,
}

impl<'run> Pictures<'run> {
    /// The planes of an output frame in `memory`, and the pictures between `passes`. Those take
    /// their memory from `spare`.
    pub(crate) fn try_new(
        queue: &'run ComputeQueue,
        shape: FrameShape,
        memory: &PlanarMemory,
        scratch: &[ScratchShape],
        passes: &[GpuPass],
        spare: &'run mut Scratch,
    ) -> Result<Self> {
        let mut output = Vec::new();
        for plane in 0..shape.layout.plane_count() {
            output.push(OutputPicture {
                picture: Picture::of_plane(shape, memory, plane)?,
                is_written: false,
            });
        }
        let scratch = scratch.iter().zip(last_uses(scratch.len(), passes));
        let scratch = scratch.map(|(&shape, last_use)| ScratchPicture {
            shape,
            last_use,
            picture: None,
        });
        Ok(Self {
            queue,
            output,
            scratch: scratch.collect(),
            free: Vec::new(),
            spare,
        })
    }

    pub(crate) fn source(&self, place: &PicturePlace) -> Result<Picture> {
        let written = match place {
            PicturePlace::Input { frame, plane } => {
                let samples = internals::gpu_samples(frame).ok_or(Error::OnGpu)?;
                return Picture::of_plane(frame.shape(), transfer::planes(samples)?, *plane);
            }
            PicturePlace::Output(plane) => {
                let output = self.output.get(*plane);
                output.map(|output| output.is_written.then_some(&output.picture))
            }
            PicturePlace::Scratch(number) => {
                let scratch = self.scratch.get(*number);
                scratch.map(|scratch| scratch.picture.as_ref())
            }
        };
        match written {
            Some(Some(picture)) => Ok(picture.clone()),
            Some(None) => Err(wrong("a pass reads a picture that no pass has written")),
            None => Err(wrong("a pass reads a picture that does not exist")),
        }
    }

    pub(crate) fn target(&mut self, place: &PicturePlace) -> Result<Picture> {
        let missing = || wrong("a pass writes a picture that does not exist");
        match place {
            PicturePlace::Input { .. } => Err(wrong("a pass writes an input frame")),
            PicturePlace::Output(plane) => {
                let output = self.output.get_mut(*plane).ok_or_else(missing)?;
                output.is_written = true;
                Ok(output.picture.clone())
            }
            PicturePlace::Scratch(number) => {
                let scratch = self.scratch.get_mut(*number).ok_or_else(missing)?;
                if let Some(picture) = &scratch.picture {
                    return Ok(picture.clone());
                }
                let size = Picture::scratch_size(&scratch.shape)?;
                let memory = match scratch::take_fitting(&mut self.free, size) {
                    Some(memory) => memory,
                    None => self.spare.take(self.queue, size)?,
                };
                let picture = Picture::scratch(&scratch.shape, memory, size);
                scratch.picture = Some(picture.clone());
                Ok(picture)
            }
        }
    }

    /// Hands on the memory of what no pass after this one uses.
    pub(crate) fn finish_pass(&mut self, number: usize) {
        for scratch in &mut self.scratch {
            if scratch.last_use == Some(number)
                && let Some(picture) = scratch.picture.take()
            {
                self.free.push(picture.range.memory);
            }
        }
    }

    /// The number of a plane of the output that no pass has written.
    pub(crate) fn missing_plane(&self) -> Option<usize> {
        self.output.iter().position(|output| !output.is_written)
    }

    /// All memory of the pictures between passes.
    pub(crate) fn into_memory(self) -> Vec<Arc<GpuMemory>> {
        let held = self
            .scratch
            .into_iter()
            .filter_map(|scratch| scratch.picture);
        let mut memory = self.free;
        memory.extend(held.map(|picture| picture.range.memory));
        memory
    }
}

/// The last pass that uses each picture between passes.
fn last_uses(count: usize, passes: &[GpuPass]) -> Vec<Option<usize>> {
    let mut last_uses = vec![None; count];
    for (number, pass) in passes.iter().enumerate() {
        for place in internals::sources(pass).chain([internals::target(pass)]) {
            if let PicturePlace::Scratch(picture) = place
                && let Some(last_use) = last_uses.get_mut(*picture)
            {
                *last_use = Some(number);
            }
        }
    }
    last_uses
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameProperties;
    use revontulet_api::GpuShader;
    use revontulet_api::GpuWork;

    use super::*;

    #[test]
    fn pictures_are_kept_until_their_last_use() {
        let shader = GpuShader::new("");
        let mut work = GpuWork::new(FrameProperties::default());
        let [first, second, unread, _unused] = [(); 4].map(|()| work.scratch(8, 8));
        work.run(GpuPass::new(&shader, &first));
        work.run(GpuPass::new(&shader, &second).read(&first));
        work.run(GpuPass::new(&shader, &unread));
        // Written again, which counts too.
        work.run(GpuPass::new(&shader, &first).read(&second));
        work.run(GpuPass::new(&shader, &GpuWork::output(0)));
        let work = internals::work_parts(work);
        let found = last_uses(work.scratch.len(), &work.passes);
        assert_eq!(found, [Some(3), Some(3), Some(2), None]);
    }
}

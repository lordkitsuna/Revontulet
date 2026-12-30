//! `Pictures`: all that the passes for one frame write.

use std::ops::RangeInclusive;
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
use revontulet_vulkan::MemoryRange;
use revontulet_vulkan::PlanarMemory;
use revontulet_vulkan::RANGE_ALIGNMENT;

use crate::gpu::failure::wrong;
use crate::gpu::picture::Picture;
use crate::gpu::placement;
use crate::gpu::placement::Lifetime;
use crate::gpu::placement::Place;
use crate::gpu::scratch::Scratch;
use crate::gpu::transfer;

/// The pictures of one output frame.
///
/// Those between passes share memory if no pass needs both. The passes run in their order, one
/// after the other.
pub(crate) struct Pictures<'run> {
    queue: &'run ComputeQueue,
    spare: &'run mut Scratch,
    output: Vec<OutputPicture>,
    scratch: Vec<ScratchPicture>,
    blocks: Vec<Block>,
}

/// A piece of memory for pictures between passes.
struct Block {
    size: usize,
    /// Set once a pass writes a picture in it.
    memory: Option<Arc<GpuMemory>>,
}

struct OutputPicture {
    picture: Picture,
    /// What was never written holds leftovers.
    is_written: bool,
}

struct ScratchPicture {
    shape: ScratchShape,
    /// `None` if no pass uses it.
    place: Option<Place>,
    /// Set once a pass writes it.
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
        let mut lifetimes = Vec::new();
        for (shape, uses) in scratch.iter().zip(uses(scratch.len(), passes)) {
            lifetimes.push(match uses {
                Some(uses) => Some(Lifetime {
                    size: Picture::scratch_size(shape)?,
                    first: *uses.start(),
                    last: *uses.end(),
                }),
                None => None,
            });
        }
        let placement = placement::place(&lifetimes, RANGE_ALIGNMENT);
        let scratch = scratch.iter().zip(placement.places);
        let scratch = scratch.map(|(&shape, place)| ScratchPicture {
            shape,
            place,
            picture: None,
        });
        let blocks = placement.blocks.into_iter();
        let blocks = blocks.map(|size| Block { size, memory: None });
        Ok(Self {
            queue,
            output,
            scratch: scratch.collect(),
            blocks: blocks.collect(),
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
                let Place { block, offset } = scratch.place.ok_or_else(missing)?;
                let block = &mut self.blocks[block];
                let memory = match &block.memory {
                    Some(memory) => Arc::clone(memory),
                    None => {
                        let memory = self.spare.take(self.queue, block.size)?;
                        Arc::clone(block.memory.insert(memory))
                    }
                };
                let range = MemoryRange {
                    memory,
                    offset,
                    size,
                };
                let picture = Picture::scratch(&scratch.shape, range);
                scratch.picture = Some(picture.clone());
                Ok(picture)
            }
        }
    }

    /// The number of a plane of the output that no pass has written.
    pub(crate) fn missing_plane(&self) -> Option<usize> {
        self.output.iter().position(|output| !output.is_written)
    }

    /// All memory of the pictures between passes.
    pub(crate) fn into_memory(self) -> Vec<Arc<GpuMemory>> {
        let blocks = self.blocks.into_iter();
        blocks.filter_map(|block| block.memory).collect()
    }
}

/// The first and the last pass that use each picture between passes.
fn uses(count: usize, passes: &[GpuPass]) -> Vec<Option<RangeInclusive<usize>>> {
    let mut uses: Vec<Option<RangeInclusive<usize>>> = vec![None; count];
    for (number, pass) in passes.iter().enumerate() {
        for place in internals::sources(pass).chain([internals::target(pass)]) {
            if let PicturePlace::Scratch(picture) = place
                && let Some(uses) = uses.get_mut(*picture)
            {
                let first = uses.as_ref().map_or(number, |uses| *uses.start());
                *uses = Some(first..=number);
            }
        }
    }
    uses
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
        let found = uses(work.scratch.len(), &work.passes);
        assert_eq!(found, [Some(0..=3), Some(1..=3), Some(2..=2), None]);
    }
}

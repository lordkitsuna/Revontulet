//! Running the choice on the GPU.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::SampleFormat;

use super::candidates::ROUNDS;
use super::shaders;
use crate::blocks::Blocks;
use crate::search::shaders as search;

/// The same as [`Choice`](super::Choice), on the GPU.
pub(crate) struct Chooser {
    blocks: Blocks,
    width: usize,
    height: usize,
    prepared: GpuShader,
    packed: GpuShader,
    chosen: GpuShader,
    agreed: GpuShader,
}

impl Chooser {
    pub(crate) fn new(blocks: &Blocks, sample: SampleFormat, width: usize, height: usize) -> Self {
        Self {
            blocks: blocks.clone(),
            width,
            height,
            prepared: search::prepared(sample),
            packed: search::packed(blocks, search::WHOLE),
            chosen: shaders::chosen(blocks),
            agreed: shaders::agreed(blocks),
        }
    }

    /// The brightness of a frame, as [`run`](Self::run) reads it.
    pub(crate) fn level(&self, work: &mut GpuWork, frame: &GpuFrame) -> GpuPicture {
        let level = work.scratch(self.width, self.height);
        work.run(GpuPass::new(&self.prepared, &level).read(&frame.plane(0)));
        let [width, height] = search::packed_size(&self.blocks, self.width, self.height);
        let packed = work.vector_scratch(width, height);
        work.run(GpuPass::new(&self.packed, &packed).read(&level));
        packed
    }

    /// The vector of each block, from the frame before to the one after. `forward` is the
    /// motion from the frame before, and `back` that from the one after. `steps` is how far the
    /// moment is on the way, of 1024.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        levels: [&GpuPicture; 2],
        [forward, back]: [&GpuFrame; 2],
        steps: i32,
    ) -> GpuPicture {
        let picture =
            |work: &mut GpuWork| work.vector_scratch(self.blocks.across, self.blocks.down);
        let mut chosen = picture(work);
        let pass = GpuPass::new(&self.chosen, &chosen)
            .read(levels[0])
            .read(levels[1])
            .read(&forward.plane(0))
            .read(&forward.plane(1))
            .read(&back.plane(0))
            .read(&back.plane(1));
        let numbers = [steps as f32, self.width as f32, self.height as f32];
        work.run(numbers.into_iter().fold(pass, GpuPass::number));
        for _ in 0..ROUNDS {
            let agreed = picture(work);
            let pass = GpuPass::new(&self.agreed, &agreed)
                .read(levels[0])
                .read(levels[1])
                .read(&chosen);
            work.run(numbers.into_iter().fold(pass, GpuPass::number));
            chosen = agreed;
        }
        chosen
    }
}

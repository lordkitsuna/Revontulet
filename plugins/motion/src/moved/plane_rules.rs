//! Making a plane of blocks from other frames, on the CPU and the GPU.

use std::sync::Arc;

use revontulet_api::ClipInfo;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;
use revontulet_api::Result;

use super::plane::Moved;
use super::plane::Plane;
use super::samples;
use super::samples::Number;
use super::settings;
use super::shaders;
use super::window::Side;
use crate::blocks::Blocks;

/// How to change one plane.
pub(super) struct PlaneRules {
    number: usize,
    size: PlaneSize,
    sides: [Side; 2],
    /// The largest sample.
    most: f32,
    /// How much samples may change, if there is a limit.
    limit: Option<f32>,
    added: GpuShader,
    last: GpuShader,
}

impl PlaneRules {
    /// `limit` is in steps of 8-bit video.
    pub(super) fn new(info: &ClipInfo, blocks: &Blocks, number: usize, limit: f32) -> Self {
        let sides = Side::both(blocks, info.layout, number);
        let limit = (limit < settings::NO_LIMIT).then(|| limit * samples::step(info.sample));
        Self {
            number,
            size: info.plane_size(number).expect("the plane exists"),
            most: info.sample.max_value().map_or(1.0, f32::from),
            limit,
            added: shaders::added(&sides),
            last: shaders::last(&sides, limit),
            sides,
        }
    }

    /// How many blocks there are in a row, and in a column.
    pub(super) fn blocks(&self) -> [usize; 2] {
        self.sides.each_ref().map(|side| side.count)
    }

    /// Mixes the blocks of `others` into `own`.
    pub(super) fn render<T: Number>(
        &self,
        own: &Frame,
        others: &[(&Frame, &[Moved])],
        output: &mut FrameMut,
    ) -> Result<()> {
        let own = Plane::new::<T>(own, self.number)?;
        let mut sum = Plane {
            samples: own.samples.clone(),
            ..own
        };
        for (other, moved) in others {
            let other = Plane::new::<T>(other, self.number)?;
            sum.add(&own, &other, &self.sides, moved);
        }
        let rows = own.samples.chunks_exact(own.width);
        let sums = sum.samples.chunks_exact(own.width);
        for ((to, own), sum) in output.rows_mut::<T>(self.number)?.zip(rows).zip(sums) {
            for ((to, own), &sum) in to.iter_mut().zip(own).zip(sum) {
                let sum = match self.limit {
                    Some(limit) => sum.max(own - limit).min(own + limit),
                    None => sum,
                };
                *to = T::from_float(sum, self.most);
            }
        }
        Ok(())
    }

    /// The same on the GPU, with at least one frame in `others`. `totals` has what the shares of
    /// each block are divided by.
    pub(super) fn run(
        &self,
        work: &mut GpuWork,
        own: &GpuFrame,
        others: &[(&GpuFrame, &GpuPicture)],
        totals: &GpuPicture,
    ) {
        let table = |side: &Side| {
            // A table needs a number, even if blocks share no samples.
            if side.rising.is_empty() {
                Arc::from([1.0])
            } else {
                Arc::clone(&side.rising)
            }
        };
        let own = own.plane(self.number);
        let mut before = own.clone();
        for (at, (other, moved)) in others.iter().enumerate() {
            let (shader, to) = if at + 1 == others.len() {
                (&self.last, GpuWork::output(self.number))
            } else {
                let to = work.scratch(self.size.width, self.size.height);
                (&self.added, to)
            };
            let pass = GpuPass::new(shader, &to)
                .read(&own)
                .read(&other.plane(self.number))
                .read(&before)
                .read(moved)
                .read(totals);
            let [across, down] = &self.sides;
            work.run(pass.table(&table(across)).table(&table(down)));
            before = to;
        }
    }
}

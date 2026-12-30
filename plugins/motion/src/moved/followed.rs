//! The filter behind `degrain` and `compensate`.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFilter;
use revontulet_api::GpuFrame;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::plane::Moved;
use super::plane::Plane;
use super::samples;
use super::samples::Number;
use super::settings;
use super::shaders;
use super::window::Side;
use crate::blocks::Blocks;
use crate::frames;
use crate::motion::Field;

/// How much blocks of other frames count, by how much they differ.
pub(super) enum Weighting {
    /// Up to as much as the block itself. One strength for each plane.
    Mean([f32; 3]),
    /// Everything below this strength, and nothing from there on.
    Replace(f32),
}

impl Weighting {
    fn strength(&self, plane: usize) -> f32 {
        match self {
            Self::Mean(strength) => strength[plane],
            Self::Replace(strength) => *strength,
        }
    }
}

/// Input 0 is the clip, and those after it are the vectors.
pub(super) struct Followed {
    name: &'static str,
    info: ClipInfo,
    /// Which frame each vector clip leads to.
    offsets: Vec<isize>,
    weighting: Weighting,
    limit: f32,
    /// For each plane.
    planes: Vec<PlaneRules>,
    first: GpuShader,
    same: GpuShader,
    weighed: GpuShader,
}

struct PlaneRules {
    sides: [Side; 2],
    added: GpuShader,
    last: GpuShader,
}

/// A frame to take blocks from.
struct Other {
    /// The number of its vector clip among the inputs.
    vectors: usize,
    frame: usize,
}

impl Followed {
    pub(super) fn clip(
        name: &'static str,
        clip: Clip,
        blocks: &Blocks,
        fields: Vec<&Field>,
        weighting: Weighting,
        limit: f32,
    ) -> Clip {
        let info = clip.info().clone();
        let planes = (0..info.plane_count()).map(|plane| {
            let sides = Side::both(blocks, info.layout, plane);
            PlaneRules {
                added: shaders::added(&sides),
                last: shaders::last(&sides, limit, info.sample),
                sides,
            }
        });
        let filter = Self {
            name,
            planes: planes.collect(),
            offsets: fields.iter().map(|field| field.offset).collect(),
            first: shaders::first(),
            same: shaders::same(),
            weighed: shaders::weighed(&weighting),
            weighting,
            limit,
            info,
        };
        let vectors = fields.into_iter().map(|field| field.vectors.clone());
        Clip::from_filter(std::iter::once(clip).chain(vectors).collect(), filter)
    }

    fn others(&self, n: usize) -> impl Iterator<Item = Other> {
        let offsets = self.offsets.iter().enumerate();
        offsets.filter_map(move |(at, &offset)| {
            let frame = frames::other(n, offset, self.info.frame_count)?;
            Some(Other {
                vectors: at + 1,
                frame,
            })
        })
    }

    /// Where the blocks were in each of the other frames.
    fn moved(
        &self,
        n: usize,
        inputs: &Inputs,
        others: &[Other],
        strength: f32,
    ) -> Result<Vec<Vec<Moved>>> {
        let mut all = Vec::new();
        let mut totals: Vec<f32> = Vec::new();
        for other in others {
            let vectors = inputs.get(other.vectors, n)?;
            let numbers = |plane| -> Result<Vec<f32>> {
                Ok(vectors.rows::<f32>(plane)?.flatten().copied().collect())
            };
            let (right, down, differences) = (numbers(0)?, numbers(1)?, numbers(2)?);
            totals.resize(right.len(), 1.0);
            let mut moved = Vec::with_capacity(right.len());
            for (at, &difference) in differences.iter().enumerate() {
                let share = match self.weighting {
                    _ if difference >= strength => 0.0,
                    Weighting::Replace(_) => 1.0,
                    Weighting::Mean(_) => {
                        let part = difference / strength;
                        (1.0 - part * part) / (1.0 + part * part)
                    }
                };
                if matches!(self.weighting, Weighting::Mean(_)) {
                    totals[at] += share;
                }
                moved.push(Moved {
                    right: right[at],
                    down: down[at],
                    share,
                });
            }
            all.push(moved);
        }
        for moved in &mut all {
            for (moved, total) in moved.iter_mut().zip(&totals) {
                moved.share /= total;
            }
        }
        Ok(all)
    }

    fn render_as<T: Number>(&self, n: usize, inputs: &Inputs, output: &mut FrameMut) -> Result<()> {
        let most = self.info.sample.max_value().map_or(1.0, f32::from);
        let limit = self.limit * samples::step(self.info.sample);
        let input = inputs.get(0, n)?;
        let mut others = Vec::new();
        for other in self.others(n) {
            let frame = inputs.get(0, other.frame)?;
            if frames::can_be_mixed(frame.properties(), input.properties()) {
                others.push(other);
            }
        }
        let mut moved = Vec::new();
        for (number, rules) in self.planes.iter().enumerate() {
            let strength = self.weighting.strength(number);
            if strength == 0.0 {
                for (to, from) in output.rows_mut::<T>(number)?.zip(input.rows::<T>(number)?) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            if number == 0 || strength != self.weighting.strength(number - 1) {
                moved = self.moved(n, inputs, &others, strength)?;
            }
            let own = Plane::new::<T>(input, number)?;
            let mut sum = Plane {
                samples: own.samples.clone(),
                ..own
            };
            for (other, moved) in others.iter().zip(&moved) {
                let other = Plane::new::<T>(inputs.get(0, other.frame)?, number)?;
                sum.add(&own, &other, &rules.sides, moved);
            }
            let rows = own.samples.chunks_exact(own.width);
            let sums = sum.samples.chunks_exact(own.width);
            for ((to, own), sum) in output.rows_mut::<T>(number)?.zip(rows).zip(sums) {
                for ((to, own), &sum) in to.iter_mut().zip(own).zip(sum) {
                    let is_limited = self.limit < settings::NO_LIMIT;
                    let sum = if is_limited {
                        sum.max(own - limit).min(own + limit)
                    } else {
                        sum
                    };
                    *to = T::from_float(sum, most);
                }
            }
        }
        Ok(())
    }
}

impl Filter for Followed {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        for other in self.others(n) {
            requests.frame(0, other.frame);
            requests.frame(other.vectors, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, n)?;
        frames::refuse_interlaced(self.name, input.properties())?;
        let mut output = context.new_frame_like(input);
        match self.info.sample {
            SampleFormat::U8 => self.render_as::<u8>(n, inputs, &mut output)?,
            SampleFormat::F32 => self.render_as::<f32>(n, inputs, &mut output)?,
            _ => self.render_as::<u16>(n, inputs, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Followed {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        frames::refuse_interlaced(self.name, frame.properties())?;
        let mut others: Vec<(GpuFrame, GpuFrame)> = Vec::new();
        for other in self.others(n) {
            let from = inputs.get(0, other.frame)?;
            if frames::can_be_mixed(from.properties(), frame.properties()) {
                others.push((from, inputs.get(other.vectors, n)?));
            }
        }
        if others.is_empty() {
            return Ok(GpuWork::same(&frame, frame.properties().clone()));
        }
        let mut work = GpuWork::new(frame.properties().clone());
        let mut moved: Vec<GpuPicture> = Vec::new();
        for (number, rules) in self.planes.iter().enumerate() {
            let strength = self.weighting.strength(number);
            if strength == 0.0 {
                let pass = GpuPass::new(&self.same, &GpuWork::output(number));
                work.run(pass.read(&frame.plane(number)));
                continue;
            }
            if number == 0 || strength != self.weighting.strength(number - 1) {
                moved = self.weigh(&mut work, &others, strength);
            }
            self.add(
                &mut work,
                &frame.plane(number),
                &others,
                &moved,
                (number, rules),
            );
        }
        Ok(work)
    }
}

impl Followed {
    /// The last picture has the sums over all frames.
    fn weigh(
        &self,
        work: &mut GpuWork,
        others: &[(GpuFrame, GpuFrame)],
        strength: f32,
    ) -> Vec<GpuPicture> {
        let blocks = &self.planes[0].sides;
        let picture = |work: &mut GpuWork| work.vector_scratch(blocks[0].count, blocks[1].count);
        let mut before = picture(work);
        work.run(GpuPass::new(&self.first, &before));
        let mut moved = Vec::new();
        for (_, vectors) in others {
            let to = picture(work);
            let pass = GpuPass::new(&self.weighed, &to)
                .read(&vectors.plane(0))
                .read(&vectors.plane(1))
                .read(&vectors.plane(2))
                .read(&before);
            work.run(pass.number(strength));
            before = to.clone();
            moved.push(to);
        }
        moved
    }

    fn add(
        &self,
        work: &mut GpuWork,
        own: &GpuPicture,
        others: &[(GpuFrame, GpuFrame)],
        moved: &[GpuPicture],
        (number, rules): (usize, &PlaneRules),
    ) {
        let size = self.info.plane_size(number).expect("the plane exists");
        let table = |side: &Side| {
            // A table needs a number, even if blocks share no samples.
            if side.rising.is_empty() {
                Arc::from([1.0])
            } else {
                Arc::clone(&side.rising)
            }
        };
        let totals = &moved[moved.len() - 1];
        let mut before = own.clone();
        for (at, ((other, _), blocks)) in others.iter().zip(moved).enumerate() {
            let (shader, to) = if at + 1 == others.len() {
                (&rules.last, GpuWork::output(number))
            } else {
                (&rules.added, work.scratch(size.width, size.height))
            };
            let pass = GpuPass::new(shader, &to)
                .read(own)
                .read(&other.plane(number))
                .read(&before)
                .read(blocks)
                .read(totals);
            work.run(
                pass.table(&table(&rules.sides[0]))
                    .table(&table(&rules.sides[1])),
            );
            before = to;
        }
    }
}

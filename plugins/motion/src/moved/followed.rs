//! The filter behind `degrain` and `compensate`.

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
use super::plane_rules::PlaneRules;
use super::samples::Number;
use super::shaders;
use crate::blocks::Blocks;
use crate::frames;
use crate::motion::Field;

/// How much blocks of other frames count, by how much they differ.
pub(super) enum Weighting {
    /// The less they differ, the more. One strength for each plane.
    Mean {
        strength: [f32; 3],
        /// The most that a block counts, by how many frames away it is. The block itself counts 1.
        shares: [f32; 6],
    },
    /// Everything below this strength, and nothing from there on.
    Replace(f32),
}

impl Weighting {
    fn strength(&self, plane: usize) -> f32 {
        match self {
            Self::Mean { strength, .. } => strength[plane],
            Self::Replace(strength) => *strength,
        }
    }

    /// The most that blocks of a frame count.
    fn share(&self, offset: isize) -> f32 {
        match self {
            Self::Mean { shares, .. } => shares[offset.unsigned_abs() - 1],
            Self::Replace(_) => 1.0,
        }
    }
}

/// Input 0 is the clip, and those after it are the vectors. The last one is the clip that other
/// frames are taken from, which can be the same as the first.
pub(super) struct Followed {
    name: &'static str,
    info: ClipInfo,
    /// The input that other frames are taken from.
    around: usize,
    /// Which frame each vector clip leads to.
    offsets: Vec<isize>,
    weighting: Weighting,
    /// For each plane.
    planes: Vec<PlaneRules>,
    first: GpuShader,
    same: GpuShader,
    weighed: GpuShader,
}

/// A frame to take blocks from.
struct Other {
    /// The number of its vector clip among the inputs.
    vectors: usize,
    frame: usize,
    /// The most that its blocks count.
    share: f32,
}

impl Followed {
    pub(super) fn clip(
        name: &'static str,
        [clip, around]: [Clip; 2],
        blocks: &Blocks,
        fields: Vec<&Field>,
        weighting: Weighting,
        limit: f32,
    ) -> Clip {
        let info = clip.info().clone();
        let planes = 0..info.plane_count();
        let planes = planes.map(|plane| PlaneRules::new(&info, blocks, plane, limit));
        let filter = Self {
            name,
            planes: planes.collect(),
            offsets: fields.iter().map(|field| field.offset).collect(),
            first: shaders::first(),
            same: shaders::same(),
            weighed: shaders::weighed(&weighting),
            weighting,
            info,
            around: fields.len() + 1,
        };
        let mut inputs = vec![clip];
        inputs.extend(fields.into_iter().map(|field| field.vectors.clone()));
        inputs.push(around);
        Clip::from_filter(inputs, filter)
    }

    fn others(&self, n: usize) -> impl Iterator<Item = Other> {
        let offsets = self.offsets.iter().enumerate();
        offsets.filter_map(move |(at, &offset)| {
            let frame = frames::other(n, offset, self.info.frame_count)?;
            Some(Other {
                vectors: at + 1,
                frame,
                share: self.weighting.share(offset),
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
                    Weighting::Mean { .. } => {
                        let part = difference / strength;
                        other.share * (1.0 - part * part) / (1.0 + part * part)
                    }
                };
                if matches!(self.weighting, Weighting::Mean { .. }) {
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
        let input = inputs.get(0, n)?;
        let mut others = Vec::new();
        for other in self.others(n) {
            let frame = inputs.get(self.around, other.frame)?;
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
            let mut pairs = Vec::new();
            for (other, moved) in others.iter().zip(&moved) {
                pairs.push((inputs.get(self.around, other.frame)?, moved.as_slice()));
            }
            rules.render::<T>(input, &pairs, output)?;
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
            requests.frame(self.around, other.frame);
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
        let mut others: Vec<GpuOther> = Vec::new();
        for other in self.others(n) {
            let from = inputs.get(self.around, other.frame)?;
            if frames::can_be_mixed(from.properties(), frame.properties()) {
                others.push(GpuOther {
                    frame: from,
                    vectors: inputs.get(other.vectors, n)?,
                    share: other.share,
                });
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
            let frames = others.iter().map(|other| &other.frame);
            let pairs: Vec<_> = frames.zip(&moved).collect();
            rules.run(&mut work, &frame, &pairs, &moved[moved.len() - 1]);
        }
        Ok(work)
    }
}

/// An [`Other`] on the GPU.
struct GpuOther {
    frame: GpuFrame,
    vectors: GpuFrame,
    share: f32,
}

impl Followed {
    /// The last picture has the sums over all frames.
    fn weigh(&self, work: &mut GpuWork, others: &[GpuOther], strength: f32) -> Vec<GpuPicture> {
        let [width, height] = self.planes[0].blocks();
        let picture = |work: &mut GpuWork| work.vector_scratch(width, height);
        let mut before = picture(work);
        work.run(GpuPass::new(&self.first, &before));
        let mut moved = Vec::new();
        for GpuOther { vectors, share, .. } in others {
            let to = picture(work);
            let pass = GpuPass::new(&self.weighed, &to)
                .read(&vectors.plane(0))
                .read(&vectors.plane(1))
                .read(&vectors.plane(2))
                .read(&before);
            work.run(pass.number(strength).number(*share));
            before = to.clone();
            moved.push(to);
        }
        moved
    }
}

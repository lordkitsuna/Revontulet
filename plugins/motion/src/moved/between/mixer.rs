//! Mixing two frames for a moment between them.

use revontulet_api::ClipInfo;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::RenderContext;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::super::choice::Choice;
use super::super::choice::Chooser;
use super::super::choice::Vectors;
use super::super::choice::Way;
use super::super::plane::Moved;
use super::super::plane_rules::PlaneRules;
use super::super::samples::Number;
use super::super::settings::NO_LIMIT;
use super::place::Place;
use super::shaders;
use crate::blocks::Blocks;
use crate::frames;
use crate::search::levels::Level;

/// Two frames and how things move between them. `T` is a frame, on the CPU or the GPU.
pub(super) struct Pair<T> {
    pub before: T,
    pub after: T,
    /// From the one before to the one after.
    pub forward: T,
    /// From the one after to the one before.
    pub back: T,
}

/// What a new frame is made from, and what it states.
pub(super) enum Shown {
    Before(FrameProperties),
    After(FrameProperties),
    Both(FrameProperties),
}

impl Shown {
    /// `new` is what the frame before states, but with the time of the new one.
    pub(super) fn new(new: FrameProperties, after: &FrameProperties, place: Place) -> Self {
        if frames::can_be_mixed(after, &new) {
            return Self::Both(new);
        }
        if !place.is_nearer_to_next() {
            return Self::Before(new);
        }
        // Its samples mean what it states itself.
        let mut shown = after.clone();
        shown.timestamp = new.timestamp;
        shown.duration = new.duration;
        shown.picture_type = None;
        Self::After(shown)
    }
}

/// What to show if the frames around the new one are of different scenes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BetweenScenes {
    Nearer,
    Before,
}

pub(super) struct Mixer {
    between_scenes: BetweenScenes,
    sample: SampleFormat,
    blocks: Blocks,
    planes: Vec<PlaneRules>,
    chooser: Chooser,
    moved: GpuShader,
}

impl Mixer {
    /// `info` is of the frames to mix.
    pub(super) fn new(info: &ClipInfo, blocks: &Blocks, between_scenes: BetweenScenes) -> Self {
        let planes = 0..info.plane_count();
        Self {
            between_scenes,
            sample: info.sample,
            planes: planes
                .map(|plane| PlaneRules::new(info, blocks, plane, NO_LIMIT))
                .collect(),
            chooser: Chooser::new(blocks, info.sample, info.width, info.height),
            moved: shaders::moved(),
            blocks: blocks.clone(),
        }
    }

    /// Whether the frame after the new one is shown if they are of different scenes.
    fn shows_next(&self, place: Place) -> bool {
        self.between_scenes == BetweenScenes::Nearer && place.is_nearer_to_next()
    }

    pub(super) fn render(
        &self,
        pair: &Pair<&Frame>,
        place: Place,
        properties: FrameProperties,
        context: &RenderContext<'_>,
    ) -> Result<Frame> {
        let vectors = [
            Vectors::new(pair.forward, Way::Forward)?,
            Vectors::new(pair.back, Way::Back)?,
        ];
        if !vectors.iter().all(|vectors| vectors.are_usable) {
            let shown = if self.shows_next(place) {
                pair.after
            } else {
                pair.before
            };
            return Ok(shown.with_properties(properties));
        }
        let mut output = context.new_frame();
        *output.properties_mut() = properties;
        let frames = [pair.before, pair.after];
        match self.sample {
            SampleFormat::U8 => self.mix::<u8>(frames, &vectors, place, &mut output)?,
            SampleFormat::F32 => self.mix::<f32>(frames, &vectors, place, &mut output)?,
            _ => self.mix::<u16>(frames, &vectors, place, &mut output)?,
        }
        Ok(output.finish())
    }

    fn mix<T: Number>(
        &self,
        [before, after]: [&Frame; 2],
        vectors: &[Vectors; 2],
        place: Place,
        output: &mut FrameMut,
    ) -> Result<()> {
        let choice = Choice {
            blocks: &self.blocks,
            levels: [Level::first(before)?, Level::first(after)?],
            steps: place.steps(),
        };
        let chosen = choice.vectors(vectors);
        let [to_before, to_after] = moved(&chosen, place);
        for rules in &self.planes {
            let others = [(before, to_before.as_slice()), (after, to_after.as_slice())];
            rules.render::<T>(before, &others, output)?;
        }
        Ok(())
    }

    /// The same on the GPU.
    pub(super) fn plan(
        &self,
        pair: &Pair<GpuFrame>,
        place: Place,
        properties: FrameProperties,
    ) -> Result<GpuWork> {
        let mut work = GpuWork::new(properties);
        let levels = [&pair.before, &pair.after].map(|frame| self.chooser.level(&mut work, frame));
        let [from_before, from_after] = &levels;
        let chosen = self.chooser.run(
            &mut work,
            [from_before, from_after],
            [&pair.forward, &pair.back],
            place.steps(),
        );
        let share = place.share();
        let next = if self.shows_next(place) { 1.0 } else { 0.0 };
        // How far the vectors lead, how much the frame counts, and how much with another scene.
        let ways = [
            [-share, 1.0 - share, 1.0 - next],
            [1.0 - share, share, next],
        ];
        let [to_before, to_after] = ways.map(|numbers| {
            let moved = work.vector_scratch(self.blocks.across, self.blocks.down);
            let pass = GpuPass::new(&self.moved, &moved)
                .read(&chosen)
                .read(&pair.forward.plane(2))
                .read(&pair.back.plane(2));
            work.run(numbers.into_iter().fold(pass, GpuPass::number));
            moved
        });
        for rules in &self.planes {
            let others = [(&pair.before, &to_before), (&pair.after, &to_after)];
            rules.run(&mut work, &pair.before, &others, &to_before);
        }
        Ok(work)
    }
}

/// Where the blocks of the new frame are in both others, and how much each counts.
fn moved(chosen: &[[i32; 2]], place: Place) -> [Vec<Moved>; 2] {
    let share = place.share();
    [(-share, 1.0 - share), (1.0 - share, share)].map(|(length, share)| {
        let moved = chosen.iter().map(|vector| Moved {
            right: vector[0] as f32 * length,
            down: vector[1] as f32 * length,
            share,
        });
        moved.collect()
    })
}

//! Finding frames whose rows belong to two moments. After `IsCombed` of VapourSynth-TDeintMod
//! (GPL-2.0-or-later).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_fields::CombMetric;
use revontulet_filters::Borders;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::ResizeKernel;

use crate::floats;
use crate::levels;

const NAME: &str = "combed_frames";

/// The largest side of a block.
const LARGEST_BLOCK: usize = 2048;

/// More than differences of samples in floats are off, in steps of 8-bit video. Without it, one of
/// exactly the threshold would count or not by chance.
const ROUNDING: f32 = 1e-3;

/// What [`combed_frames`](crate::ScriptsExt::combed_frames) takes for combs.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CombedFramesSettings {
    /// By how much a sample has to stand out from those above and below, from 0 to 255 in steps of
    /// 8-bit video. 6 by default. 10 to 12 suit video with few combs.
    pub threshold: f32,
    /// How to tell whether a sample is combed. [`CombMetric::Shape`] by default.
    pub metric: CombMetric,
    /// Columns of the blocks that combs are counted in, a power of two from 4 to 2048. Blocks
    /// overlap by half. 16 by default.
    pub block_width: usize,
    /// Rows of these blocks, a power of two from 4 to 2048. 16 by default.
    pub block_height: usize,
    /// How many combed samples a block may have, without the frame counting as combed. Those
    /// count that are combed together with the samples above and below. 64 by default. It has to
    /// be less than the samples of a block.
    pub allowed: usize,
}

impl Default for CombedFramesSettings {
    fn default() -> Self {
        Self {
            threshold: 6.0,
            metric: CombMetric::Shape,
            block_width: 16,
            block_height: 16,
            allowed: 64,
        }
    }
}

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

impl CombedFramesSettings {
    fn validate(&self) -> Result<()> {
        if !(0.0..=255.0).contains(&self.threshold) {
            let reason = format!("it is {}, but must be from 0 to 255", self.threshold);
            return Err(invalid("threshold", reason));
        }
        for (argument, size) in [
            ("block_width", self.block_width),
            ("block_height", self.block_height),
        ] {
            if !size.is_power_of_two() || !(4..=LARGEST_BLOCK).contains(&size) {
                let reason =
                    format!("it is {size}, but must be a power of two from 4 to {LARGEST_BLOCK}");
                return Err(invalid(argument, reason));
            }
        }
        let samples = self.block_width * self.block_height;
        if self.allowed >= samples {
            let reason = format!(
                "it is {}, but a block has {samples} samples, so no frame would count",
                self.allowed
            );
            return Err(invalid("allowed", reason));
        }
        Ok(())
    }
}

pub(crate) fn combed_frames(clip: Clip, settings: &CombedFramesSettings) -> Result<Clip> {
    settings.validate()?;
    let info = clip.info().clone();
    if info.layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: PlaneLayout::Rgb,
        });
    }
    // Here rows of two moments are compared on purpose, so no step may refuse the frames.
    let brightness = clip.clone().plane(0)?;
    let brightness = brightness.set_field_order(FieldOrder::Progressive);
    let combed = combed(brightness, settings)?;
    let most = most_in_a_block(combed, settings)?;

    let white = levels::mask_white(info.sample);
    let as_large_as = |width, height| {
        let most = most.clone();
        most.resize(width, height, ResizeKernel::Point)
    };
    let mark = |number: usize| {
        let count = Formula::from(Read::clip(number).plane(0));
        // Halves, as the counts are whole numbers.
        let is_combed = count.is_above(settings.allowed as f32 + 0.5);
        Some(is_combed.choose(white, 0.0))
    };
    let mut others = vec![as_large_as(info.width, info.height)?];
    let mut colours = None;
    if let Some(size) = info.plane_size(1) {
        others.push(as_large_as(size.width, size.height)?);
        colours = mark(2);
    }
    let formulas = [mark(1), colours.clone(), colours];
    clip.calculate(others, &PlaneFormulas::new(formulas))
}

/// White for samples that are combed together with those above and below, and black for others, in
/// floats.
fn combed(brightness: Clip, settings: &CombedFramesSettings) -> Result<Clip> {
    let height = brightness.info().height as f32;
    let row = |down: i32| {
        // Rows beyond the edges are mirrored.
        let near = Formula::from(Read::clip(1).shifted(0, down));
        let mirrored = Formula::from(Read::clip(1).shifted(0, -down));
        let at = Formula::row() + down as f32;
        let is_beyond = if down < 0 {
            at.is_below(0.0)
        } else {
            at.is_above(height - 1.0)
        };
        is_beyond.choose(mirrored, near)
    };
    let rounding = if brightness.info().sample == SampleFormat::F32 {
        ROUNDING
    } else {
        0.0
    };
    let threshold = settings.threshold + rounding;
    let over = Formula::clip(1) - row(-1);
    let under = Formula::clip(1) - row(1);
    // Above 0 if the sample is brighter than both or darker than both, and then the smaller
    // difference.
    let nearer = over.min(&under).max(Formula::from(0.0) - over.max(&under));
    let is_combed = match settings.metric {
        CombMetric::Product => (over * under)
            .is_above(threshold * threshold)
            .choose(255.0, 0.0),
        _ => {
            let shape = row(-2) + row(2) + Formula::clip(1) * 4.0 - (row(-1) + row(1)) * 3.0;
            let stands_out = shape.abs().is_above(threshold * 6.0).choose(255.0, 0.0);
            nearer.is_above(threshold).choose(stands_out, 0.0)
        }
    };
    let format = floats::format_of(brightness.clone())?;
    let combed = format.calculate([brightness], &PlaneFormulas::all(is_combed))?;

    let near = |down| Formula::from(Read::clip(0).shifted(0, down));
    let all = near(-1).min(near(0)).min(near(1));
    // The outermost rows do not have both.
    let from_top = Formula::row().min(height - 1.0 - Formula::row());
    let inside = from_top.is_above(0.5).choose(all, 0.0);
    combed.calculate([], &PlaneFormulas::all(inside))
}

/// The most samples in any block, in the first sample of a picture.
fn most_in_a_block(combed: Clip, settings: &CombedFramesSettings) -> Result<Clip> {
    // Counted in quarters of blocks, of which four make each block. Empty ones at the right and at
    // the bottom complete the last blocks.
    let (width, height) = (settings.block_width / 2, settings.block_height / 2);
    let across = combed.info().width.div_ceil(width) + 1;
    let down = combed.info().height.div_ceil(height) + 1;
    let mut borders = Borders::default();
    borders.right = across * width - combed.info().width;
    borders.bottom = down * height - combed.info().height;
    let shares = combed.add_borders(borders, [0.0; 3])?;
    let shares = shares.resize(across, down, ResizeKernel::Mean)?;
    let quarter = |right, down| Formula::from(Read::clip(0).shifted(right, down));
    let block = quarter(0, 0) + quarter(1, 0) + quarter(0, 1) + quarter(1, 1);
    // White is 1 in floats, of which sums are exact.
    let count = block / 255.0 * (width * height) as f32;
    let counts = shares.calculate([], &PlaneFormulas::all(count))?;
    counts.plane_maximum().crop(0..1, 0..1)
}

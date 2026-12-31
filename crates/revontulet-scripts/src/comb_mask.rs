//! Showing where the rows of a frame belong to two moments. After `CombMask` and `CombMaskMT` of
//! vapoursynth-zip (MIT).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_fields::CombMetric;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;

use crate::levels;

const NAME: &str = "comb_mask";

/// More than differences of samples in floats are off, in steps of 8-bit video. Without it, one of
/// exactly the threshold would count or not by chance.
const ROUNDING: f32 = 1e-3;

/// What [`comb_mask`](crate::ScriptsExt::comb_mask) takes for combs. All limits are from 0 to 255,
/// in steps of 8-bit video.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CombMaskSettings {
    /// By how much a sample has to stand out from those above and below. 6 by default.
    pub threshold: f32,
    /// How to tell whether a sample is combed. [`CombMetric::Shape`] by default.
    pub metric: CombMetric,
    /// Samples that stand out by this or more are white, and those between `threshold` and this are
    /// grey. It has to be above `threshold`, and `metric` has to be [`CombMetric::Product`]. `None`
    /// by default: then all that count are white.
    pub white_from: Option<f32>,
    /// Only what changed by more than this since the frame before counts, there or in the row above
    /// or below. The first frame is then black. 9 by default. With 0 it is whatever changed at all,
    /// and with `None` still pictures count too.
    pub motion: Option<f32>,
    /// Whether the samples to the left and right of a combed one count as well. On by default.
    pub widens: bool,
}

impl Default for CombMaskSettings {
    fn default() -> Self {
        Self {
            threshold: 6.0,
            metric: CombMetric::Shape,
            white_from: None,
            motion: Some(9.0),
            widens: true,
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

impl CombMaskSettings {
    fn validate(&self) -> Result<()> {
        for (argument, limit) in [
            ("threshold", Some(self.threshold)),
            ("white_from", self.white_from),
            ("motion", self.motion),
        ] {
            if let Some(limit) = limit
                && !(0.0..=255.0).contains(&limit)
            {
                let reason = format!("it is {limit}, but must be from 0 to 255");
                return Err(invalid(argument, reason));
            }
        }
        let Some(white_from) = self.white_from else {
            return Ok(());
        };
        if white_from <= self.threshold {
            let reason = format!(
                "it is {white_from}, but must be above `threshold`, {}",
                self.threshold
            );
            return Err(invalid("white_from", reason));
        }
        if self.metric != CombMetric::Product {
            let reason = "only `CombMetric::Product` can give grey".to_owned();
            return Err(invalid("white_from", reason));
        }
        Ok(())
    }
}

pub(crate) fn comb_mask(clip: Clip, settings: &CombMaskSettings) -> Result<Clip> {
    settings.validate()?;
    let sample = clip.info().sample;
    let white = levels::mask_white(sample);
    let combs = Combs {
        clip: 0,
        threshold: settings.threshold,
        metric: settings.metric,
        sample,
    };
    let mut mask = match settings.white_from {
        None => combs.white_or(white),
        Some(white_from) => {
            let least = settings.threshold * settings.threshold;
            let part = (combs.product() - least) / (white_from * white_from - least);
            part.clamp(0.0, 1.0) * white
        }
    };
    if let Some(limit) = settings.motion {
        let change = |down| {
            let now = Formula::from(Read::clip(0).shifted(0, down));
            (now - Read::clip(0).shifted(0, down).later(-1)).abs()
        };
        let change = change(-1).max(change(0)).max(change(1));
        let has_moved = change.is_above(limit + rounding(sample));
        mask = has_moved.choose(mask, 0.0);
    }
    // Rows of two moments are compared on purpose, so no step may refuse the frames.
    let source = clip.clone().set_field_order(FieldOrder::Progressive);
    let mask = source.calculate([], &PlaneFormulas::all(mask))?;
    let near = |right| Formula::from(Read::clip(1).shifted(right, 0));
    let made = if settings.widens {
        near(-1).max(near(0)).max(near(1))
    } else {
        near(0)
    };
    // From `clip`, so that the frames state what they did before.
    clip.calculate([mask], &PlaneFormulas::all(made))
}

fn rounding(sample: SampleFormat) -> f32 {
    if sample == SampleFormat::F32 {
        ROUNDING
    } else {
        0.0
    }
}

/// How to find the combed samples of a clip.
#[derive(Clone, Copy)]
pub(crate) struct Combs {
    /// The number of the clip in the formula.
    pub clip: usize,
    pub threshold: f32,
    pub metric: CombMetric,
    pub sample: SampleFormat,
}

impl Combs {
    /// A sample of a row up to two above or below. Rows beyond the edges are mirrored there.
    fn row(self, down: i32) -> Formula {
        let at = |down| Formula::from(Read::clip(self.clip).shifted(0, down));
        // How many rows there are up to the edge.
        let left = if down < 0 {
            Formula::row()
        } else {
            Formula::height() - 1.0 - Formula::row()
        };
        let inside = left
            .is_above(down.abs() as f32 - 0.5)
            .choose(at(down), at(0));
        left.is_below(0.5).choose(at(-down), inside)
    }

    /// The product of the differences from the rows above and below.
    fn product(self) -> Formula {
        let here = Formula::clip(self.clip);
        (here.clone() - self.row(-1)) * (here - self.row(1))
    }

    /// `white` for combed samples, and 0 for others.
    pub(crate) fn white_or(self, white: f32) -> Formula {
        let threshold = self.threshold + rounding(self.sample);
        if self.metric == CombMetric::Product {
            let is_combed = self.product().is_above(threshold * threshold);
            return is_combed.choose(white, 0.0);
        }
        let here = Formula::clip(self.clip);
        let over = here.clone() - self.row(-1);
        let under = here.clone() - self.row(1);
        // Above 0 if the sample is brighter than both or darker than both, and then the smaller
        // difference.
        let nearer = over.min(&under).max(Formula::from(0.0) - over.max(&under));
        let shape = self.row(-2) + self.row(2) + here * 4.0 - (self.row(-1) + self.row(1)) * 3.0;
        let stands_out = shape.abs().is_above(threshold * 6.0).choose(white, 0.0);
        nearer.is_above(threshold).choose(stands_out, 0.0)
    }
}

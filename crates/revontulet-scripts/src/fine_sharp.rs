//! Sharpening fine detail more than strong edges. After `fine_sharp` of vs-jetpack (MIT), whose idea
//! is Didée's FineSharp.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_smooth::SmoothExt;

use crate::floats;
use crate::sharpened_planes;

const NAME: &str = "fine_sharp";

/// The usual `softening` for some strengths. In between, it lies on the line between two of them.
const USUAL_SOFTENING: [[f32; 2]; 10] = [
    [0.0, 0.0],
    [0.5, 0.1],
    [1.0, 0.6],
    [2.0, 0.9],
    [2.5, 1.0],
    [3.0, 1.09],
    [3.5, 1.15],
    [4.0, 1.19],
    [8.0, 1.249],
    [255.0, 1.5],
];

/// How strongly the last step sharpens before it is limited.
const EDGE_SHARPENING: f32 = 9.9;

/// The eight samples around one, as columns to the right and rows down.
const AROUND: [[i32; 2]; 8] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [-1, 0],
    [1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
];

/// Putting each of these pairs in order, one after the other, sorts eight numbers.
const SORTING_PAIRS: [[usize; 2]; 19] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [1, 2],
    [5, 6],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
    [2, 4],
    [3, 5],
    [1, 2],
    [3, 4],
    [5, 6],
];

/// How [`fine_sharp`](crate::ScriptsExt::fine_sharp) works. "Detail" is how far a sample is from its
/// surroundings, in steps of 8-bit video.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FineSharpSettings {
    /// How much sharper detail gets, from 0 to 255. 2 by default.
    pub strength: f32,
    /// How much of what was added is taken back where it is not finer than its surroundings, from 0 to
    /// 1.5. This makes halos at edges weaker. `None`, the default, goes with `strength`: 0.6 for
    /// 1, 0.9 for 2 and 1.19 for 4.
    pub softening: Option<f32>,
    /// How much of a last sharpening of edges to mix in, from 0 to 1. It cannot make halos, as it
    /// stays within the samples around. 0.19 by default.
    pub edge_sharpening: f32,
    /// Detail of this many steps gets just `strength` more, but for the damping. Finer detail gains
    /// more in proportion, stronger detail less. From 0.001 to 255, 1.49 by default.
    pub neutral_detail: f32,
    /// How uneven that is, from 1, where all detail gains in proportion, to 100. 1.272 by default.
    pub unevenness: f32,
    /// Keeps the faintest detail, which mostly is noise, from gaining much: that whose square is below
    /// this. From 0 to 65025. `None`, the default, is 0.1 more than `strength`.
    pub faint_damping: Option<f32>,
    /// The same for detail below this many steps, but milder. From 0 to 255, 0.01 by default.
    pub mild_damping: f32,
    /// What the surroundings are. [`FineSharpSurroundings::BlurThenMedian`] by default.
    pub surroundings: FineSharpSurroundings,
}

/// What [`fine_sharp`](crate::ScriptsExt::fine_sharp) compares a sample with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FineSharpSurroundings {
    /// The median of a blur. Weaker.
    #[default]
    BlurThenMedian,
    /// The blur of a median. Stronger.
    MedianThenBlur,
}

impl Default for FineSharpSettings {
    fn default() -> Self {
        Self {
            strength: 2.0,
            softening: None,
            edge_sharpening: 0.19,
            neutral_detail: 1.49,
            unevenness: 1.272,
            faint_damping: None,
            mild_damping: 0.01,
            surroundings: FineSharpSurroundings::default(),
        }
    }
}

impl FineSharpSettings {
    fn validate(&self) -> Result<()> {
        let from_0 = |most| 0.0..=most;
        let checks = [
            ("strength", Some(self.strength), from_0(255.0)),
            ("softening", self.softening, from_0(1.5)),
            ("edge_sharpening", Some(self.edge_sharpening), from_0(1.0)),
            ("neutral_detail", Some(self.neutral_detail), 0.001..=255.0),
            ("unevenness", Some(self.unevenness), 1.0..=100.0),
            ("faint_damping", self.faint_damping, from_0(65025.0)),
            ("mild_damping", Some(self.mild_damping), from_0(255.0)),
        ];
        for (argument, value, allowed) in checks {
            if let Some(value) = value
                && !allowed.contains(&value)
            {
                let (least, most) = allowed.into_inner();
                return Err(Error::invalid_argument(
                    NAME,
                    argument,
                    format!("it is {value}, but must be from {least} to {most}"),
                ));
            }
        }
        Ok(())
    }
}

/// `strength` is from 0 to 255.
fn usual_softening(strength: f32) -> f32 {
    let mut found = 0.0;
    for [[from, low], [to, high]] in USUAL_SOFTENING.array_windows() {
        if strength >= *from {
            found = low + (high - low) * ((strength - from) / (to - from)).min(1.0);
        }
    }
    found
}

pub(crate) fn fine_sharp(clip: Clip, settings: &FineSharpSettings) -> Result<Clip> {
    settings.validate()?;
    let blur = |clip: Clip| clip.blur(Blur::Binomial(1), Blur::Binomial(1));
    // Rounding in each step would hide the finest detail.
    let changing = floats::of(sharpened_planes::changing_planes(&clip)?)?;
    let surroundings = match settings.surroundings {
        FineSharpSurroundings::BlurThenMedian => blur(changing.clone())?.median(1)?,
        FineSharpSurroundings::MedianThenBlur => blur(changing.clone().median(1)?)?,
    };
    let added = PlaneFormulas::all(added(settings));
    let added = changing.clone().calculate([surroundings], &added)?;
    let softening = settings
        .softening
        .unwrap_or_else(|| usual_softening(settings.strength));
    let [sample, added_sample, soft_sample] = [0, 1, 2].map(Formula::clip);
    let sharper = sample + added_sample - soft_sample * softening;
    let soft = blur(added.clone())?;
    let sharper = changing.calculate([added, soft], &PlaneFormulas::all(sharper))?;
    let result = if settings.edge_sharpening > 0.0 {
        let blurred = sharper.clone().blur(Blur::Mean(1), Blur::Mean(1))?;
        let edges = PlaneFormulas::all(with_sharper_edges(settings.edge_sharpening));
        sharper.calculate([blurred], &edges)?
    } else {
        sharper
    };
    sharpened_planes::store(clip, result)
}

/// What to add to a sample of clip 0, with its surroundings in clip 1.
fn added(settings: &FineSharpSettings) -> Formula {
    let detail = Formula::clip(0) - Formula::clip(1);
    let size = detail.abs();
    let square = &detail * &detail;
    let faint_damping = settings.faint_damping.unwrap_or(settings.strength + 0.1);
    let curve = (&size / settings.neutral_detail).pow(1.0 / settings.unevenness);
    let mild = &detail / (&size + settings.mild_damping);
    let faint = &square / (&square + faint_damping);
    let added = curve * mild * faint * settings.strength;
    // A sample that is no number is not above 0. So it does not spread through the blur.
    size.is_above(0.0).choose(added, 0.0)
}

/// Clip 0 with a share of itself sharpened, with its blur in clip 1.
fn with_sharper_edges(share: f32) -> Formula {
    let [sample, blurred] = [0, 1].map(Formula::clip);
    let mut around =
        AROUND.map(|[right, down]| Formula::from(SampleRead::clip(0).shifted(right, down)));
    for [first, second] in SORTING_PAIRS {
        let (low, high) = (
            around[first].min(&around[second]),
            around[first].max(&around[second]),
        );
        (around[first], around[second]) = (low, high);
    }
    // Beyond the second lowest and highest there may be single spots.
    let (least, most) = (sample.min(&around[1]), sample.max(&around[6]));
    let sharp = &sample + (&sample - blurred) * EDGE_SHARPENING;
    &sample + (sharp.clamp(least, most) - &sample) * share
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_softening_goes_with_the_strength() {
        let expected = [
            (0.0, 0.0),
            (0.25, 0.05),
            (2.0, 0.9),
            (6.0, 1.2195),
            (255.0, 1.5),
        ];
        for (strength, expected) in expected {
            let found = usual_softening(strength);
            assert!(
                (found - expected).abs() < 1e-5,
                "{strength}: {found}, {expected}"
            );
        }
    }
}

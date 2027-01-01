//! The settings, and the two filters that they become.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Result;

use super::choice::Rules;
use super::filter;
use super::still;
use super::still::Limits;
use crate::levels;
use crate::timing::Timing;

pub(crate) const NAME: &str = "tdeint";

/// How to deinterlace with [`tdeint`](crate::FieldsExt::tdeint).
///
/// Thresholds are in steps of 8-bit video, from 0 to 255.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TdeintSettings {
    /// Makes a frame of each field, so twice as many, and motion stays smooth. If
    /// not, the second field only helps to fill in the first. On by default.
    pub both_fields: bool,
    /// Which field comes first. `Unspecified`, the default, goes by what each frame
    /// states, and leaves progressive frames as they are. The others treat every
    /// frame as interlaced. `Progressive` is an error.
    pub order: FieldOrder,
    /// A clip that another filter has deinterlaced, with as many frames as the result. Its
    /// samples are used where the picture moves. Without one, those are a cubic mean of
    /// the rows above and below.
    pub fallback: Option<Clip>,
    /// Whether to look for motion. On by default. Without it every missing sample counts as
    /// moving, which only makes sense with a `comb_threshold`.
    pub detects_motion: bool,
    /// For how many fields in a row a sample has to stand still, from 6 to 16. More make
    /// fewer mistakes, but find less that stands still. For the 10 that are the default,
    /// 19 fields around each moment are looked at.
    pub length: usize,
    /// Whether the rows above and below have to agree. `Direction` by default.
    pub agreement: TdeintAgreement,
    /// What makes a sample change more without motion. `Compensated` by default.
    pub contrast: TdeintContrast,
    /// Which samples around one count for its contrast. `Eight` by default.
    pub neighbours: TdeintNeighbours,
    /// By how much noise alone changes a sample, in addition to the contrast. 2 by default.
    pub noise: f32,
    /// A sample that changes by no more than this stands still. 4 by default.
    pub min_threshold: f32,
    /// One that changes by more than this moves. 75 by default. It wins over the other.
    pub max_threshold: f32,
    /// A sample that may move or not stands still if that many of the 8 around it do: from 0
    /// to 8, and 4 by default.
    pub still_neighbours: usize,
    /// If given, moving samples are only replaced where the frame looks combed, and this is
    /// by how much a row has to stand out for that. `None` by default: for video that is
    /// all interlaced, that is better.
    pub comb_threshold: Option<f32>,
    /// How to tell whether a sample is combed. `Shape` by default.
    pub comb_metric: CombMetric,
    /// By how many samples to widen what moves to the left and right, up to 64, and half as
    /// many in planes with half the columns. None by default.
    pub widened_by: usize,
    /// Whether the colours move wherever the brightness does. For RGB, green and blue
    /// follow red. On by default.
    pub links_planes: bool,
}

/// Whether the rows above and below a missing sample have to agree that the picture stands
/// still, and with which fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TdeintAgreement {
    /// One of them is enough. This keeps the most details.
    Never,
    /// Only if the picture stands still with either the fields before or those after, but
    /// not across.
    Direction,
    /// Always. This makes the fewest mistakes.
    Always,
}

/// How to measure the contrast around a sample. Where there is more, small shifts between
/// fields change the sample more without real motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TdeintContrast {
    /// The largest difference from the samples around it, for the distance that they really
    /// have. Rows of a field are twice as far apart as columns, for example.
    Compensated,
    /// The largest difference from the samples around it.
    Largest,
    /// The difference between the darkest and the brightest of all of them.
    Range,
}

/// The samples around one in its field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TdeintNeighbours {
    /// Above, below, left and right.
    Four,
    /// Also those diagonally beside it.
    Eight,
}

/// How to tell whether a sample is combed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CombMetric {
    /// It stands out from the rows above and below, and from the shape of the five rows
    /// around it.
    Shape,
    /// The product of the differences from the rows above and below is large. This finds
    /// more.
    Product,
}

impl Default for TdeintSettings {
    fn default() -> Self {
        Self {
            both_fields: true,
            order: FieldOrder::Unspecified,
            fallback: None,
            detects_motion: true,
            length: 10,
            agreement: TdeintAgreement::Direction,
            contrast: TdeintContrast::Compensated,
            neighbours: TdeintNeighbours::Eight,
            noise: 2.0,
            min_threshold: 4.0,
            max_threshold: 75.0,
            still_neighbours: 4,
            comb_threshold: None,
            comb_metric: CombMetric::Shape,
            widened_by: 0,
            links_planes: true,
        }
    }
}

pub(crate) fn tdeint(clip: Clip, settings: &TdeintSettings) -> Result<Clip> {
    let invalid = |argument, reason| Error::invalid_argument(NAME, argument, reason);
    for (argument, value) in [
        ("noise", settings.noise),
        ("min_threshold", settings.min_threshold),
        ("max_threshold", settings.max_threshold),
        ("comb_threshold", settings.comb_threshold.unwrap_or(0.0)),
    ] {
        if !(0.0..=255.0).contains(&value) {
            let reason = format!("it is {value}, but must be from 0 to 255");
            return Err(invalid(argument, reason));
        }
    }
    for (argument, value, range) in [
        ("length", settings.length, 6..=16),
        ("still_neighbours", settings.still_neighbours, 0..=8),
        ("widened_by", settings.widened_by, 0..=64),
    ] {
        if !range.contains(&value) {
            let (least, most) = range.into_inner();
            let reason = format!("it is {value}, but must be from {least} to {most}");
            return Err(invalid(argument, reason));
        }
    }
    let input = clip.info().clone();
    input.validate()?;
    let guide = settings.fallback.as_ref();
    let timing = Timing::try_new(NAME, &input, settings.both_fields, settings.order, guide)?;
    let step = levels::step(input.sample) as f32;
    let level = |threshold: f32| (threshold * step) as i32;
    let still = settings.detects_motion.then(|| {
        let limits = Limits {
            contrast: settings.contrast,
            uses_diagonals: settings.neighbours == TdeintNeighbours::Eight,
            noise: level(settings.noise),
            least: level(settings.min_threshold),
            most: level(settings.max_threshold),
            still_neighbours: settings.still_neighbours,
        };
        still::still(clip.clone(), limits)
    });
    let rules = Rules {
        length: settings.length,
        detects_motion: settings.detects_motion,
        agreement: settings.agreement,
        comb_threshold: settings.comb_threshold.map(level),
        comb_metric: settings.comb_metric,
    };
    let widened_by = settings.widened_by;
    let inputs = filter::Clips {
        clip,
        still,
        guide: guide.cloned(),
    };
    Ok(filter::weave(
        inputs,
        timing,
        rules,
        widened_by,
        settings.links_planes,
    ))
}

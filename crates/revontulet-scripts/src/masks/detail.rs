//! Lines and texture, after `detail_mask` and `multi_detail_mask` of vs-jetpack (MIT,
//! Jaded-Encoding-Thaumaturgy).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;

use crate::levels;

/// The most that `grow` can do.
const MAX_RADIUS: usize = 64;

/// The eight neighbours of a sample, clockwise from the left top: how far to the right and down.
const AROUND: [(i32, i32); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];

/// What [`detail_mask`](crate::ScriptsExt::detail_mask) takes for detail.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DetailMaskSettings {
    /// Where the samples in a circle span this much or more, there is texture: `brz_mm`. In steps
    /// of 8-bit video from 0 to 255. 6.375 by default.
    pub contrast: f32,
    /// How far that circle reaches, from 1 to 64 samples: `rady` of `minmax`. 3 by default.
    pub radius: usize,
    /// From this strength on there is an edge: `brz_ed`, times 255. 11.475 by default. See `edge_method`
    /// for how strong edges are: with the defaults, a step of 1 is one, so banding of 8-bit video
    /// is too.
    pub edge_strength: f32,
    /// How edges are found. [`DetailEdges::Kirsch`] by default.
    pub edge_method: DetailEdges,
    /// How much to blur before looking, so that noise is no detail: the standard deviation of the
    /// bell curve, from 0 to 64 samples. 0, which is not at all, by default.
    pub blur: f32,
}

/// How [`detail_mask`](crate::ScriptsExt::detail_mask) finds edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DetailEdges {
    /// The strongest of eight directions. An edge counts 15 times as much as it is high. The
    /// default.
    Kirsch,
    /// The slope across and down. An edge counts 3 times as much as it is high.
    Prewitt,
}

impl Default for DetailMaskSettings {
    fn default() -> Self {
        Self {
            contrast: 0.025 * 255.0,
            radius: 3,
            edge_strength: 0.045 * 255.0,
            edge_method: DetailEdges::Kirsch,
            blur: 0.0,
        }
    }
}

pub(crate) fn detail_mask(clip: Clip, settings: &DetailMaskSettings) -> Result<Clip> {
    let name = "detail_mask";
    if !(1..=MAX_RADIUS).contains(&settings.radius) {
        return Err(Error::invalid_argument(
            name,
            "radius",
            format!(
                "it is {}, but must be from 1 to {MAX_RADIUS}",
                settings.radius
            ),
        ));
    }
    check(name, "contrast", settings.contrast, 255.0)?;
    check(name, "edge_strength", settings.edge_strength, f32::MAX)?;
    check(name, "blur", settings.blur, 64.0)?;
    let mut clip = brightness(name, clip)?;
    if settings.blur > 0.0 {
        let blur = Blur::Gaussian(settings.blur);
        clip = clip.blur(blur, blur)?;
    }
    detail(&clip, settings)
}

pub(crate) fn line_mask(clip: Clip, threshold: f32) -> Result<Clip> {
    let name = "line_mask";
    check(name, "threshold", threshold, 255.0)?;
    let clip = brightness(name, clip)?;
    let of = |radius, edge_strength| {
        let settings = DetailMaskSettings {
            // Only black beside white spans so much.
            contrast: 255.0,
            radius,
            edge_strength,
            edge_method: DetailEdges::Prewitt,
            blur: 0.0,
        };
        detail(&clip, &settings)
    };
    let strong = of(1, 24.3 * threshold)?;
    let weak = of(3, 2.0 * threshold)?;
    // The original also needs a strong edge within 4 samples, which this includes.
    let near = strong.grow(1, MaskShape::Square)?;
    let both = Formula::clip(0).min(Formula::clip(1));
    weak.calculate([near], &PlaneFormulas::all(both))
}

fn check(filter: &'static str, argument: &'static str, value: f32, most: f32) -> Result<()> {
    if (0.0..=most).contains(&value) {
        return Ok(());
    }
    Err(Error::invalid_argument(
        filter,
        argument,
        format!("it is {value}, but must be from 0 to {most}"),
    ))
}

fn brightness(filter: &'static str, clip: Clip) -> Result<Clip> {
    if clip.info().layout == PlaneLayout::Rgb {
        return Err(Error::unsupported_layout(filter, PlaneLayout::Rgb));
    }
    clip.plane(0)
}

/// The largest and the smallest sample in a circle around each one.
pub(super) fn extremes(clip: &Clip, radius: usize) -> Result<[Clip; 2]> {
    // One step in three goes as far to the corners as to the sides, which makes a circle.
    let square = radius.div_ceil(3);
    let cross = radius - square;
    let largest = clip.clone().grow(square, MaskShape::Square)?;
    let largest = largest.grow(cross, MaskShape::Diamond)?;
    let smallest = clip.clone().shrink(square, MaskShape::Square)?;
    let smallest = smallest.shrink(cross, MaskShape::Diamond)?;
    Ok([largest, smallest])
}

/// White where there is texture or an edge, with soft borders and without single samples.
fn detail(clip: &Clip, settings: &DetailMaskSettings) -> Result<Clip> {
    let [largest, smallest] = extremes(clip, settings.radius)?;
    let range = Formula::clip(1) - Formula::clip(2);
    let edge = match settings.edge_method {
        DetailEdges::Kirsch => kirsch(),
        DetailEdges::Prewitt => prewitt(),
    };
    let white = levels::mask_white(clip.info().sample);
    let is_flat = |strength: Formula, least: f32| strength.is_below(least).choose(0.0, white);
    let found = is_flat(range, settings.contrast).max(is_flat(edge, settings.edge_strength));
    let found = clip
        .clone()
        .calculate([largest, smallest], &PlaneFormulas::all(found))?;
    found
        .calculate([], &PlaneFormulas::all(without_dots()))?
        .calculate([], &PlaneFormulas::all(softened()))
}

/// Mode 22 of `RemoveGrain`, which holds a sample between the means of opposite neighbours. The
/// plugin leaves out the outermost rows and columns, where dots would stay.
fn without_dots() -> Formula {
    let means = [0, 1, 2, 3].map(|first| {
        let [one, other] = [AROUND[first], AROUND[first + 4]]
            .map(|(right, down)| Formula::from(SampleRead::clip(0).shifted(right, down)));
        (one + other) / 2.0
    });
    let [one, two, three, four] = &means;
    let least = one.min(two).min(three).min(four);
    let most = one.max(two).max(three).max(four);
    Formula::clip(0).clamp(least, most)
}

/// Mode 11 of `RemoveGrain`, in the outermost rows and columns too.
fn softened() -> Formula {
    let weights = [[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]];
    SampleRead::clip(0).weighted(weights) / 16.0
}

/// The operator of Kirsch: three neighbours beside each other count 5 times, the others -3 times.
fn kirsch() -> Formula {
    let near = AROUND.map(|(right, down)| Formula::from(SampleRead::clip(0).shifted(right, down)));
    let sum = near
        .iter()
        .skip(1)
        .fold(near[0].clone(), |sum, near| sum + near);
    let mut most = Formula::from(0.0);
    for first in 0..near.len() {
        let [one, two, three] = [0, 1, 2].map(|next| &near[(first + next) % near.len()]);
        let strength = (one + two + three) * 8.0 - &sum * 3.0;
        most = most.max(strength.abs());
    }
    most
}

fn prewitt() -> Formula {
    let across = SampleRead::clip(0).weighted([[1.0, 0.0, -1.0]; 3]);
    let down = SampleRead::clip(0).weighted([[1.0; 3], [0.0; 3], [-1.0; 3]]);
    (&across * &across + &down * &down).sqrt()
}

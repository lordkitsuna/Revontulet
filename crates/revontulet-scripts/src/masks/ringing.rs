//! Where ringing is, after `ringing_mask` of vs-jetpack (MIT, Jaded-Encoding-Thaumaturgy).

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;

use crate::dehalo;
use crate::floats;
use crate::levels;

const NAME: &str = "ringing_mask";

/// White, as formulas see it in floats.
const WHITE: f32 = 255.0;

/// What [`ringing_mask`](crate::ScriptsExt::ringing_mask) finds. For strengths, the operator of
/// Prewitt counts an edge 3 times as much as it is high, in steps of 8-bit video.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RingingMaskSettings {
    /// How far from an edge the mask is, from 1 to 16 samples. 2 by default, which gives a band of
    /// about 4 samples beside an edge. More does not make it wider, but moves it away from the
    /// edge: with 8, only the samples 7 to 9 away are white.
    pub radius: usize,
    /// How strong edges with ringing are: weaker ones than the start have none, and those
    /// from the end on have it fully. The start is from 0 to 255, and the end at least 1 more and
    /// up to 510. About `80.0..131.0` by default.
    pub strong_edges: Range<f32>,
    /// From this strength on, edges stay black themselves, as far as `radius` is above 1, and so
    /// does what is between those that are close together. It is often detail. From 0 to 255, and
    /// about 66 by default.
    pub kept_edges: f32,
}

impl Default for RingingMaskSettings {
    fn default() -> Self {
        // `thmi`, `thmi + thlima - thlimi`, and `thlimi + brz * (thma - thmi)` of the original.
        Self {
            radius: 2,
            strong_edges: 0.315 * WHITE..0.512 * WHITE,
            kept_edges: 0.259_75 * WHITE,
        }
    }
}

pub(crate) fn ringing_mask(clip: Clip, settings: &RingingMaskSettings) -> Result<Clip> {
    dehalo::check(NAME, "radius", settings.radius as f32, [1.0, 16.0])?;
    let Range {
        start: none,
        end: full,
    } = settings.strong_edges;
    dehalo::check(NAME, "strong_edges", none, [0.0, WHITE])?;
    // At least a step more, so that nothing is divided by 0.
    dehalo::check(NAME, "strong_edges", full, [none + 1.0, 2.0 * WHITE])?;
    dehalo::check(NAME, "kept_edges", settings.kept_edges, [0.0, WHITE])?;
    dehalo::check_layout(NAME, &clip)?;
    let brightness = clip.plane(0)?;
    let edges = dehalo::edges(floats::of(brightness.clone())?)?;

    let is_kept = Formula::clip(0).is_below(settings.kept_edges);
    let kept = edges.clone();
    let kept = kept.calculate([], &PlaneFormulas::all(is_kept.choose(0.0, WHITE)))?;
    // Gaps between edges close, and then the borders become soft.
    let kept = kept.grow(settings.radius, MaskShape::Square)?;
    let kept = kept.shrink(2, MaskShape::Square)?;
    let kept = kept.blur(Blur::Binomial(2), Blur::Binomial(2))?;

    let strong = (Formula::clip(0) - none) / (full - none) * WHITE;
    let strong = edges.calculate([], &PlaneFormulas::all(strong.clamp(0.0, WHITE)))?;
    let around = strong.clone().grow(settings.radius, MaskShape::Square)?;
    let [around_sample, strong_sample, kept_sample] = [0, 1, 2].map(Formula::clip);
    let beside = (around_sample - strong_sample.max(kept_sample)).max(0.0);
    let beside = around.calculate([strong, kept], &PlaneFormulas::all(beside))?;
    let beside = beside.blur(Blur::Binomial(1), Blur::Binomial(1))?;

    let white = levels::mask_white(brightness.info().sample);
    let mask = (Formula::clip(1) * 4.0).min(WHITE) * (white / WHITE);
    brightness.calculate([beside], &PlaneFormulas::all(mask))
}

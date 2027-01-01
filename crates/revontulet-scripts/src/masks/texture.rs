//! Faint texture, after `texture_mask` of vs-jetpack (MIT, Jaded-Encoding-Thaumaturgy).

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;

use super::detail;
use crate::dehalo;
use crate::floats;
use crate::levels;

const NAME: &str = "texture_mask";

/// White, as formulas see it in floats.
const WHITE: f32 = 255.0;

/// What [`texture_mask`](crate::ScriptsExt::texture_mask) takes for texture.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TextureMaskSettings {
    /// How far the circle reaches in which samples are compared, from 1 to 16 samples. 2 by
    /// default.
    pub radius: usize,
    /// How much the samples in the circle span where texture begins, in steps of 8-bit video, from 0
    /// to 255: the mask is black up to the start, and white from the end on. `1.75..2.5` by default.
    pub faintest: Range<f32>,
    /// The same where contrast gets too strong for texture: white up to the start, which is above
    /// the end of `faintest`, and black from the end on. `5.0..10.0` by default.
    pub strongest: Range<f32>,
    /// From this strength on, an edge within 4 samples makes a place black. The operator of Prewitt
    /// counts an edge 3 times as much as it is high. Strong texture has such edges too: raise this
    /// along with `strongest`. From 0 to 1530, 40 by default.
    pub far_edge_strength: f32,
    /// The same for an edge within 2 samples. 20 by default.
    pub near_edge_strength: f32,
    /// How soft the mask is. It also spreads that far over edges. `Blur::Mean(8)` by default.
    pub blur: Blur,
}

impl Default for TextureMaskSettings {
    fn default() -> Self {
        Self {
            radius: 2,
            faintest: 1.75..2.5,
            strongest: 5.0..10.0,
            far_edge_strength: 40.0,
            near_edge_strength: 20.0,
            blur: Blur::Mean(8),
        }
    }
}

pub(crate) fn texture_mask(clip: Clip, settings: &TextureMaskSettings) -> Result<Clip> {
    dehalo::check(NAME, "radius", settings.radius as f32, [1.0, 16.0])?;
    let (faintest, strongest) = (&settings.faintest, &settings.strongest);
    for (argument, range, least, from) in [
        ("faintest", faintest, 0.0, "0"),
        (
            "strongest",
            strongest,
            faintest.end.next_up(),
            "above `faintest`",
        ),
    ] {
        if !(least <= range.start && range.start < range.end && range.end <= WHITE) {
            let reason = format!("{range:?} does not rise from {from} to at most 255");
            return Err(Error::invalid_argument(NAME, argument, reason));
        }
    }
    let (far, near) = (settings.far_edge_strength, settings.near_edge_strength);
    dehalo::check(NAME, "far_edge_strength", far, [0.0, 1530.0])?;
    dehalo::check(NAME, "near_edge_strength", near, [0.0, 1530.0])?;
    dehalo::check_layout(NAME, &clip)?;
    let brightness = clip.plane(0)?;
    let source = floats::of(brightness.clone())?;

    let [largest, smallest] = detail::extremes(&source, settings.radius)?;
    let span = Formula::clip(0) - Formula::clip(1);
    let rises = (&span - faintest.start) / (faintest.end - faintest.start);
    let falls = (strongest.end - span) / (strongest.end - strongest.start);
    let texture = rises.min(falls).clamp(0.0, 1.0) * WHITE;
    let texture = largest.calculate([smallest], &PlaneFormulas::all(texture))?;

    let edges = dehalo::edges(source)?;
    let calm = |strongest: f32, samples| {
        let is_calm = Formula::clip(0).is_below(strongest).choose(WHITE, 0.0);
        let calm = edges.clone().calculate([], &PlaneFormulas::all(is_calm))?;
        calm.shrink(samples, MaskShape::Square)
    };
    let [own, far_calm, near_calm] = [0, 1, 2].map(Formula::clip);
    let all = PlaneFormulas::all(own.min(far_calm).min(near_calm));
    let texture = texture.calculate([calm(far, 4)?, calm(near, 2)?], &all)?;
    let texture = texture.blur(settings.blur, settings.blur)?;
    let white = levels::mask_white(brightness.info().sample);
    let mask = Formula::clip(1) * (white / WHITE);
    brightness.calculate([texture], &PlaneFormulas::all(mask))
}

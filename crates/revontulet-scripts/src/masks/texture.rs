//! Faint texture, after `texture_mask` of vs-jetpack (MIT, Jaded-Encoding-Thaumaturgy).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Shape;

use super::detail;
use crate::dehalo;
use crate::floats;
use crate::levels;

const NAME: &str = "texture_mask";

/// White, as formulas see it in floats.
const WHITE: f32 = 255.0;

/// What [`texture_mask`](crate::ScriptsExt::texture_mask) takes for texture.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct TextureMaskSettings {
    /// How far the circle reaches in which samples are compared, from 1 to 16 samples. 2 by
    /// default.
    pub radius: usize,
    /// How much the samples in the circle span where there is texture, in steps of 8-bit video, from
    /// 0 to 255 and each number larger than the one before. The mask is black up to the first and from
    /// the last on, and white between the other two. 1.75, 2.5, 5 and 10 by default.
    pub range: [f32; 4],
    /// From these strengths on, an edge within 4 samples and one within 2 samples make a place black.
    /// The operator of Prewitt counts an edge 3 times as much as it is high. Strong texture has
    /// such edges too: raise these along with `range`. From 0 to 1530, 40 and 20 by default.
    pub edges: [f32; 2],
    /// How soft the mask is. It also spreads that far over edges. `Blur::Mean(8)` by default.
    pub blur: Blur,
}

impl Default for TextureMaskSettings {
    fn default() -> Self {
        Self {
            radius: 2,
            range: [1.75, 2.5, 5.0, 10.0],
            edges: [40.0, 20.0],
            blur: Blur::Mean(8),
        }
    }
}

pub(crate) fn texture_mask(clip: Clip, settings: &TextureMaskSettings) -> Result<Clip> {
    dehalo::check(NAME, "radius", settings.radius as f32, [1.0, 16.0])?;
    let is_rising = settings.range.is_sorted_by(|one, next| one < next);
    let [begins, full, fades, ends] = settings.range;
    if !is_rising || begins < 0.0 || ends > WHITE {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "range",
            reason: format!("{:?} do not rise from 0 to 255", settings.range),
        });
    }
    for strength in settings.edges {
        dehalo::check(NAME, "edges", strength, [0.0, 1530.0])?;
    }
    dehalo::check_layout(NAME, &clip)?;
    let brightness = clip.plane(0)?;
    let source = floats::of(brightness.clone())?;

    let [largest, smallest] = detail::extremes(&source, settings.radius)?;
    let span = Formula::clip(0) - Formula::clip(1);
    let rises = (&span - begins) / (full - begins);
    let falls = (ends - span) / (ends - fades);
    let texture = rises.min(falls).clamp(0.0, 1.0) * WHITE;
    let texture = largest.calculate([smallest], &PlaneFormulas::all(texture))?;

    let edges = dehalo::edges(source)?;
    let calm = |strongest: f32, samples| {
        let is_calm = Formula::clip(0).is_below(strongest).choose(WHITE, 0.0);
        let calm = edges.clone().calculate([], &PlaneFormulas::all(is_calm))?;
        calm.shrink(samples, Shape::Square)
    };
    let [far, near] = settings.edges;
    let [own, far_calm, near_calm] = [0, 1, 2].map(Formula::clip);
    let all = PlaneFormulas::all(own.min(far_calm).min(near_calm));
    let texture = texture.calculate([calm(far, 4)?, calm(near, 2)?], &all)?;
    let texture = texture.blur(settings.blur, settings.blur)?;
    let white = levels::mask_white(brightness.info().sample);
    let mask = Formula::clip(1) * (white / WHITE);
    brightness.calculate([texture], &PlaneFormulas::all(mask))
}

//! The mean with a blurred picture, where edges are weak enough.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_filters::Shape;

use super::settings;
use super::settings::DehaloAlphaSettings;

const SHARP: ResizeKernel = ResizeKernel::Lanczos { taps: 3 };
/// Mitchell's own numbers. It hardly rings, which limits must not.
const SOFT: ResizeKernel = ResizeKernel::Bicubic {
    b: 1.0 / 3.0,
    c: 1.0 / 3.0,
};

pub(crate) fn dehalo_alpha(clip: Clip, settings: &DehaloAlphaSettings) -> Result<Clip> {
    const NAME: &str = "dehalo_alpha";
    settings.validate(NAME)?;
    settings::check_layout(NAME, &clip)?;
    let made = without_halos(clip.clone().plane(0)?, settings)?;
    clip.calculate([made], &PlaneFormulas::first(Formula::clip(1)))
}

/// For a clip with one plane.
pub(super) fn without_halos(clip: Clip, settings: &DehaloAlphaSettings) -> Result<Clip> {
    let blur = Blur::Gaussian(settings.blur);
    let blurred = clip.clone().blur(blur, blur)?;
    let [strength, blurred_strength] = [&clip, &blurred].map(|clip| -> Result<Clip> {
        let most = clip.clone().grow(1, Shape::Square)?;
        let least = clip.clone().shrink(1, Shape::Square)?;
        most.calculate(
            [least],
            &PlaneFormulas::all(Formula::clip(0) - Formula::clip(1)),
        )
    });
    // How much of an edge is gone in the blurred picture. Of no edge, nothing is.
    let strength_there = Formula::clip(2);
    let lost = (&strength_there - Formula::clip(3)) / &strength_there * 255.0;
    let kept = (lost - settings.low_sensitivity)
        * ((strength_there + 256.0) / 512.0 + settings.high_sensitivity / 100.0);
    let kept = (kept / 255.0).clamp(0.0, 1.0);
    let mixed = Formula::clip(1) + (Formula::clip(0) - Formula::clip(1)) * kept;
    let others = [blurred, strength?, blurred_strength?];
    let mixed = clip.clone().calculate(others, &PlaneFormulas::all(mixed))?;

    let held = held(&clip, mixed, settings.enlargement)?;
    let removed = Formula::clip(0) - Formula::clip(1);
    let part = removed.is_above(0.0).choose(settings.bright, settings.dark);
    let formula = Formula::clip(0) - removed * part;
    clip.calculate([held], &PlaneFormulas::all(formula))
}

/// Holds `clip` to the smallest and the largest sample of `mixed` around each one. That happens in
/// a larger picture, so that slanted edges stay smooth.
fn held(clip: &Clip, mixed: Clip, enlargement: f32) -> Result<Clip> {
    let least = mixed.clone().shrink(1, Shape::Square)?;
    let most = mixed.grow(1, Shape::Square)?;
    let held = Formula::clip(0).clamp(Formula::clip(1), Formula::clip(2));
    let held = PlaneFormulas::all(held);
    let (width, height) = (clip.info().width, clip.info().height);
    let larger = |side: usize| (side as f32 * enlargement).round_ties_even() as usize;
    let (larger_width, larger_height) = (larger(width), larger(height));
    if (larger_width, larger_height) == (width, height) {
        return clip.clone().calculate([least, most], &held);
    }
    let least = least.resize(larger_width, larger_height, SOFT)?;
    let most = most.resize(larger_width, larger_height, SOFT)?;
    let large = clip.clone().resize(larger_width, larger_height, SHARP)?;
    let large = large.calculate([least, most], &held)?;
    large.resize(width, height, SHARP)
}

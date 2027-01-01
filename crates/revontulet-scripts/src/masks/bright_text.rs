//! Bright text, after `luma_credit_mask` of vs-jetpack (MIT, Jaded-Encoding-Thaumaturgy).

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;

use super::steps;
use crate::dehalo;
use crate::levels;

const NAME: &str = "bright_text_mask";

pub(crate) fn bright_text_mask(clip: Clip, threshold: f32) -> Result<Clip> {
    dehalo::check(NAME, "threshold", threshold, [0.0, 255.0])?;
    dehalo::check_layout(NAME, &clip)?;
    let brightness = clip.plane(0)?;
    let white = levels::mask_white(brightness.info().sample);
    let own = Formula::clip(0);
    let bright = own.is_above(threshold).choose(own, 0.0);
    let found = bright.min(edge_strength()).clamp(0.0, white);
    let found = brightness.calculate([], &PlaneFormulas::all(found))?;
    let grown = found.grow(4, MaskShape::Square)?;
    steps::inflated(steps::inflated(grown)?)
}

/// By differences of 5x5 samples, those in the middle counting more: `FDoG`.
fn edge_strength() -> Formula {
    let beside = [1.0, 2.0, 3.0, 2.0, 1.0];
    let along = [1.0, 1.0, 0.0, -1.0, -1.0];
    let across = SampleRead::clip(0).weighted(beside.map(|row| along.map(|side| row * side)));
    let down = SampleRead::clip(0).weighted(along.map(|side| beside.map(|column| column * side)));
    (&across * &across + &down * &down).sqrt() / 2.0
}

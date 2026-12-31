//! Finding where scenes begin, as `SCDetect` of VapourSynth does.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::ResizeKernel;

use crate::floats;
use crate::levels;

const NAME: &str = "scene_starts";

/// More than an average in floats is off, in steps of 8-bit video. Without it, a change of exactly
/// the threshold would count or not by chance.
const ROUNDING: f32 = 1e-3;

pub(crate) fn scene_starts(clip: Clip, threshold: f32) -> Result<Clip> {
    if clip.info().layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: PlaneLayout::Rgb,
        });
    }
    if !(0.0..=255.0).contains(&threshold) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "threshold",
            reason: format!("it is {threshold}, but must be from 0 to 255"),
        });
    }
    let info = clip.info().clone();
    let brightness = floats::of(clip.clone().plane(0)?)?;
    // At the first frame, this reads that frame itself.
    let before = Read::clip(0).later(-1);
    let change = (Formula::clip(0) - before).abs();
    let change = brightness.calculate([], &PlaneFormulas::all(change))?;
    let change = change.plane_average();
    let white = levels::mask_white(info.sample);
    let is_start = |change: usize| {
        let change = Formula::from(Read::clip(change).plane(0));
        Some(change.is_above(threshold + ROUNDING).choose(white, 0.0))
    };
    let mut others = vec![change.clone()];
    let mut colours = 1;
    if let Some(size) = info
        .plane_size(1)
        .filter(|&size| Some(size) != info.plane_size(0))
    {
        // All its samples are the same, so there are no fields to mix.
        let change = change.set_field_order(FieldOrder::Progressive);
        others.push(change.resize(size.width, size.height, ResizeKernel::Point)?);
        colours = 2;
    }
    let formulas = PlaneFormulas::new([is_start(1), is_start(colours), is_start(colours)]);
    clip.calculate(others, &formulas)
}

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

/// How many frames before and after each one belong to its scene, up to `frames`, as two
/// clips as large as `format`.
pub(crate) fn scene_lengths(
    clip: &Clip,
    format: &Clip,
    frames: usize,
    threshold: f32,
) -> Result<[Clip; 2]> {
    let size = [format.info().width, format.info().height];
    let starts = scene_starts(clip.clone().plane(0)?, threshold)?;
    // All samples are the same, so there are no fields to mix.
    let starts = starts.set_field_order(FieldOrder::Progressive);

    let starts = floats::of(starts.crop(0..1, 0..1)?)?;
    let length = |begins: fn(isize) -> isize| {
        let mut length = Formula::from(0.0);
        for distance in (1..=frames).rev() {
            let start = Read::clip(0).later(begins(distance.cast_signed()));
            let is_start = Formula::from(start).is_above(0.5);
            length = is_start.choose(0.0, length + 1.0);
        }
        let length = starts.clone().calculate([], &PlaneFormulas::all(length))?;
        length.resize(size[0], size[1], ResizeKernel::Point)
    };
    // The scene goes on before this frame unless it begins here, and after it unless one begins in
    // the next frame.
    Ok([
        length(|distance| 1 - distance)?,
        length(|distance| distance)?,
    ])
}

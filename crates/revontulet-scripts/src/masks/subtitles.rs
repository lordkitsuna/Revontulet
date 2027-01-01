//! Finding subtitles that are part of the picture, with the help of a clip without them.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_smooth::SmoothExt;

use super::steps;
use crate::levels;
use crate::levels::Levels;

/// A letter and its border are so close together, in samples.
const BORDER: i32 = 4;

/// How far from there a letter may go on.
const FOLLOWED: usize = 32;

/// How far a mask may grow at the end.
const MOST_GROWTH: usize = 64;

fn check_growth(filter: &'static str, growth: usize) -> Result<()> {
    if growth <= MOST_GROWTH {
        return Ok(());
    }
    Err(Error::invalid_argument(
        filter,
        "growth",
        format!("it is {growth}, but must be at most {MOST_GROWTH}"),
    ))
}

pub(crate) fn subtitle_mask(clip: Clip, clean: Clip, growth: Option<usize>) -> Result<Clip> {
    const NAME: &str = "subtitle_mask";
    let growth = growth.unwrap_or((clip.info().width / 200).min(MOST_GROWTH));
    check_growth(NAME, growth)?;
    let [clip, clean] = steps::brightness_of(NAME, "clean", clip, clean)?;
    let levels = Levels::of(clip.info().sample);
    let height = levels.white - levels.black;
    let white = levels::mask_white(clip.info().sample);

    // Where white and black meet.
    let near = Formula::from(SampleRead::clip(0).shifted(BORDER, 0));
    let is_border = (Formula::clip(0) - near).abs().is_above(0.7 * height);
    let borders = PlaneFormulas::all(is_border.choose(white, 0.0));
    let borders = clip.clone().calculate([], &borders)?;

    // Bright or dark, and not so in the other clip.
    let [own, other] = [clip, clean].map(|clip| clip.blur(Blur::Mean(1), Blur::Mean(1)));
    let sample = Formula::clip(0);
    let is_extreme = sample.is_above(levels.at(0.8)) | sample.is_below(levels.at(0.2));
    let differs = (&sample - Formula::clip(1)).abs().is_above(0.1 * height);
    let changed = PlaneFormulas::all((is_extreme & differs).choose(white, 0.0));
    let changed = own?.calculate([other?], &changed)?;
    let changed = changed.grow(2, MaskShape::Square)?;

    let mask = steps::followed(borders, &changed, FOLLOWED)?;
    let mask = steps::inflated(steps::inflated(mask.grow(growth, MaskShape::Square)?)?)?;
    mask.blur(Blur::Mean(1), Blur::Mean(1))
}

pub(crate) fn fading_subtitle_mask(
    clip: Clip,
    clean: Clip,
    least: f32,
    growth: usize,
) -> Result<Clip> {
    const NAME: &str = "fading_subtitle_mask";
    check_growth(NAME, growth)?;
    if !(least > 0.0 && least <= 255.0) {
        return Err(Error::invalid_argument(
            NAME,
            "least",
            format!("it is {least}, but must be above 0 and at most 255"),
        ));
    }
    let [clip, clean] = steps::brightness_of(NAME, "clean", clip, clean)?;
    let white = levels::mask_white(clip.info().sample);
    // The operator of Sobel after a mean of 3x3, in one step so that nothing is rounded between.
    let across = [
        [1.0, 1.0, 0.0, -1.0, -1.0],
        [3.0, 3.0, 0.0, -3.0, -3.0],
        [4.0, 4.0, 0.0, -4.0, -4.0],
        [3.0, 3.0, 0.0, -3.0, -3.0],
        [1.0, 1.0, 0.0, -1.0, -1.0],
    ];
    let down = [0, 1, 2, 3, 4].map(|row| across.map(|weights| weights[row]));
    let edges = |clip| {
        let [across, down] =
            [across, down].map(|weights| SampleRead::clip(clip).weighted(weights) / 9.0);
        (&across * &across + &down * &down).sqrt().min(255.0)
    };
    let is_new = (edges(0) - edges(1)).is_at_least(least);
    let mask = PlaneFormulas::all(is_new.choose(white, 0.0));
    let mask = clip.calculate([clean], &mask)?.median(1)?;
    let mut mask = mask.grow(growth, MaskShape::Square)?;
    for _ in 0..4 {
        mask = steps::inflated(mask)?;
    }
    Ok(mask)
}

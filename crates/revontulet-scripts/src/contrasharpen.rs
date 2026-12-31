//! Bringing back sharpness that a filter took away. After `contrasharpening` and
//! `contrasharpening_dehalo` of vs-jetpack, whose idea is Didée's.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_smooth::SmoothExt;

/// The original multiplies `level` by this.
const DEHALO_SCALE: f32 = 2.5;

/// A sample and the eight around it, as columns to the right and rows down.
const SQUARE: [[i32; 2]; 9] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [-1, 0],
    [0, 0],
    [1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
];

/// Putting each of these pairs in order, one after the other, sorts nine numbers.
const SORTING_PAIRS: [[usize; 2]; 25] = [
    [0, 3],
    [1, 7],
    [2, 5],
    [4, 8],
    [0, 7],
    [2, 4],
    [3, 8],
    [5, 6],
    [0, 2],
    [1, 3],
    [4, 5],
    [7, 8],
    [1, 4],
    [3, 6],
    [5, 7],
    [0, 1],
    [2, 4],
    [3, 5],
    [6, 8],
    [2, 3],
    [4, 5],
    [6, 7],
    [1, 2],
    [3, 4],
    [5, 6],
];

pub(crate) fn contrasharpen(clip: Clip, original: Clip, radius: usize) -> Result<Clip> {
    if !(1..=3).contains(&radius) {
        return Err(Error::InvalidArgument {
            filter: "contrasharpen",
            argument: "radius",
            reason: format!("it is {radius}, but must be from 1 to 3"),
        });
    }
    check_format("contrasharpen", &clip, &original)?;
    let blur = Blur::Binomial(radius);
    let changing = changing_planes(&clip)?;
    // The middle one of the sample, a blur and a median, so that spots are not sharpened.
    let [sample, blurred, median] = [0, 1, 2].map(Formula::clip);
    let middle = sample.min(&blurred).max(sample.max(&blurred).min(median));
    let others = [
        changing.clone().blur(blur, blur)?,
        changing.clone().median(radius)?,
    ];
    let calm = changing.calculate(others, &PlaneFormulas::all(middle))?;
    let soft = calm.clone().blur(blur, blur)?;

    let [calm_sample, soft_sample] = [2, 3].map(Formula::clip);
    let sharper = calm_sample - soft_sample;
    // No sample may change by more than the third smallest and largest change around it.
    let mut removed = SQUARE.map(|[right, down]| {
        let [filtered, before] = [0, 1].map(|clip| Read::clip(clip).shifted(right, down));
        Formula::from(before) - Formula::from(filtered)
    });
    for [first, second] in SORTING_PAIRS {
        let (low, high) = (
            removed[first].min(&removed[second]),
            removed[first].max(&removed[second]),
        );
        (removed[first], removed[second]) = (low, high);
    }
    let limited = sharper.clamp(&removed[2], &removed[6]);
    let is_smaller = limited.abs().is_at_most(sharper.abs());
    let change = is_smaller.choose(limited, sharper);
    let formulas = formulas(&clip, Formula::clip(0) + change);
    clip.calculate([original, calm, soft], &formulas)
}

pub(crate) fn contrasharpen_dehaloed(clip: Clip, original: Clip, level: f32) -> Result<Clip> {
    if !(0.0..=10.0).contains(&level) {
        return Err(Error::InvalidArgument {
            filter: "contrasharpen_dehaloed",
            argument: "level",
            reason: format!("it is {level}, but must be from 0 to 10"),
        });
    }
    check_format("contrasharpen_dehaloed", &clip, &original)?;
    let blur = Blur::Binomial(1);
    let soft = changing_planes(&clip)?.blur(blur, blur)?;
    let median = soft.clone().median(2)?;
    let held = held_to_those_around(Formula::clip(0), 1);
    let calm = soft
        .clone()
        .calculate([median], &PlaneFormulas::all(held))?;

    let [sample, before, soft_sample] = [0, 1, 2].map(Formula::clip);
    let calm_sample = held_to_those_around(soft_sample.clone(), 3);
    let sharper = &sample + (soft_sample - calm_sample) * (level * DEHALO_SCALE);
    let held = sharper.clamp(sample.min(&before), sample.max(&before));
    let formulas = formulas(&clip, held);
    clip.calculate([original, soft, calm], &formulas)
}

/// The number, held to the range of the square of nine samples of a clip.
fn held_to_those_around(number: Formula, clip: usize) -> Formula {
    let samples = SQUARE.map(|[right, down]| Formula::from(Read::clip(clip).shifted(right, down)));
    let [first, rest @ ..] = samples;
    let (mut least, mut most) = (first.clone(), first);
    for sample in rest {
        least = least.min(&sample);
        most = most.max(sample);
    }
    number.clamp(least, most)
}

/// The brightness alone, or all of RGB.
fn changing_planes(clip: &Clip) -> Result<Clip> {
    match clip.info().layout {
        PlaneLayout::Grey | PlaneLayout::Rgb => Ok(clip.clone()),
        _ => clip.clone().plane(0),
    }
}

/// A formula for those planes. The others stay.
fn formulas(clip: &Clip, formula: Formula) -> PlaneFormulas {
    match clip.info().layout {
        PlaneLayout::Rgb => PlaneFormulas::all(formula),
        _ => PlaneFormulas::first(formula),
    }
}

fn check_format(filter: &'static str, clip: &Clip, original: &Clip) -> Result<()> {
    let described = |of: &Clip| (of.info().shape(), of.info().frame_count);
    if described(clip) == described(original) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter,
        argument: "original",
        reason: "it needs the format, size and length of the clip".to_owned(),
    })
}

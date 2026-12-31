//! A rectangle.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

use crate::levels;

const NAME: &str = "area_mask";

const MAX_SOFTNESS: f32 = 1000.0;

/// How many samples a place is outside `kept` along one side, and 0 inside.
fn outside(place: &Formula, kept: &Range<usize>) -> Formula {
    // At most 65536, which floats hold exactly.
    let (first, last) = (kept.start as f32, (kept.end - 1) as f32);
    (Formula::from(first) - place).max(place - last).max(0.0)
}

pub(crate) fn area_mask(
    clip: Clip,
    columns: &Range<usize>,
    rows: &Range<usize>,
    softness: f32,
) -> Result<Clip> {
    let invalid = |argument, reason| Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    };
    let (width, height) = (clip.info().width, clip.info().height);
    for (argument, kept, length) in [("columns", columns, width), ("rows", rows, height)] {
        if kept.is_empty() || kept.end > length {
            let reason = format!("{kept:?} has to hold at least one of the {length} there are");
            return Err(invalid(argument, reason));
        }
    }
    if !(0.0..=MAX_SOFTNESS).contains(&softness) {
        let reason = format!("it is {softness}, but must be from 0 to {MAX_SOFTNESS}");
        return Err(invalid("softness", reason));
    }
    let white = levels::mask_white(clip.info().sample);
    let across = outside(&Formula::column(), columns);
    let down = outside(&Formula::row(), rows);
    let distance = (&across * &across + &down * &down).sqrt();
    let part = (Formula::from(1.0) - distance / (softness + 1.0)).max(0.0);
    let mask = clip
        .plane(0)?
        .calculate([], &PlaneFormulas::all(part * white))?;
    // It is the same picture for both fields.
    Ok(mask.set_field_order(FieldOrder::Progressive))
}

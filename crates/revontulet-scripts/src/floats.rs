//! Clips in floats, for sums that whole numbers would round.

use revontulet_api::Clip;
use revontulet_api::ColourDescription;
use revontulet_api::ColourRange;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_filters::Conversion;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

/// A grey clip with the same numbers in floats, so that black stays at 16 in limited range. Frames
/// do not have to state their range.
pub(crate) fn of(plane: Clip) -> Result<Clip> {
    if plane.info().sample == SampleFormat::F32 {
        return Ok(plane);
    }
    let format = format_of(plane.clone())?;
    format.calculate([plane], &PlaneFormulas::all(Formula::clip(1)))
}

/// A clip in floats as large as `plane`, for formulas that make floats from whole numbers. What it
/// shows does not matter.
///
/// [`of`] stores numbers from 0 to 1, and formulas do not get exactly the same ones back. Where a
/// number exactly at a limit counts, they have to read `plane` itself.
pub(crate) fn format_of(plane: Clip) -> Result<Clip> {
    if plane.info().sample == SampleFormat::F32 {
        return Ok(plane);
    }
    // `convert` only gives the format here, so any range will do.
    let mut stated = ColourDescription::default();
    stated.range = ColourRange::Full;
    let mut conversion = Conversion::default();
    conversion.sample = Some(SampleFormat::F32);
    plane.set_colour(stated).convert(&conversion)
}

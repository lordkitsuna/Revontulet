//! Filters that sharpen change the brightness alone, or all of RGB.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

/// The brightness alone, or all of RGB.
pub(crate) fn changing_planes(clip: &Clip) -> Result<Clip> {
    match clip.info().layout {
        PlaneLayout::Grey | PlaneLayout::Rgb => Ok(clip.clone()),
        _ => clip.clone().plane(0),
    }
}

/// A formula for those planes. The others stay.
pub(crate) fn formulas(clip: &Clip, formula: Formula) -> PlaneFormulas {
    match clip.info().layout {
        PlaneLayout::Rgb => PlaneFormulas::all(formula),
        _ => PlaneFormulas::first(formula),
    }
}

pub(crate) fn check_format(filter: &'static str, clip: &Clip, original: &Clip) -> Result<()> {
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

/// Puts the changed planes back, in the format of `clip`.
pub(crate) fn store(clip: Clip, changed: Clip) -> Result<Clip> {
    let formulas = formulas(&clip, Formula::clip(1));
    clip.calculate([changed], &formulas)
}

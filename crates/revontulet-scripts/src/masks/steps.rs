//! Steps that masks are made with.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::Shape;

/// Lets `found` grow by one sample at a time, but only to where `allowed` is white too. It
/// begins where both are.
pub(crate) fn followed(found: Clip, allowed: &Clip, samples: usize) -> Result<Clip> {
    let both = PlaneFormulas::all(Formula::clip(0).min(Formula::clip(1)));
    let mut found = found.calculate([allowed.clone()], &both)?;
    for _ in 0..samples {
        let near = found.grow(1, Shape::Square)?;
        found = near.calculate([allowed.clone()], &both)?;
    }
    Ok(found)
}

/// The mean of the eight samples around each one, where that is larger.
pub(crate) fn inflated(clip: Clip) -> Result<Clip> {
    let around = Read::clip(0).weighted([[1.0, 1.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0]]);
    let formula = Formula::clip(0).max(around / 8.0);
    clip.calculate([], &PlaneFormulas::all(formula))
}

/// The brightness of both, which has to have the same format.
pub(super) fn brightness_of(
    filter: &'static str,
    argument: &'static str,
    clip: Clip,
    other: Clip,
) -> Result<[Clip; 2]> {
    for clip in [&clip, &other] {
        if clip.info().layout == PlaneLayout::Rgb {
            return Err(Error::UnsupportedLayout {
                filter,
                found: PlaneLayout::Rgb,
            });
        }
    }
    let numbers = |info: &ClipInfo| (info.sample, info.width, info.height, info.frame_count);
    if numbers(clip.info()) != numbers(other.info()) {
        let text = |info: &ClipInfo| {
            let (sample, width, height, frames) = numbers(info);
            format!("{frames} frames of {width}x{height} in {sample:?}")
        };
        let (found, expected) = (text(other.info()), text(clip.info()));
        return Err(Error::InvalidArgument {
            filter,
            argument,
            reason: format!("it has {found}, and the clip {expected}"),
        });
    }
    Ok([clip.plane(0)?, other.plane(0)?])
}

//! Changing masks, and mixing clips with them.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::Formula;
use crate::Read;
use crate::ResizeKernel;
use crate::calculate;
use crate::calculate::Kind;
use crate::calculate::Parts;
use crate::resize;

/// More would make too many filters.
const MAX_RADIUS: usize = 64;

/// The samples around one: how far to the right and down.
const SIDES: [(i32, i32); 4] = [(0, -1), (-1, 0), (1, 0), (0, 1)];
const CORNERS: [(i32, i32); 4] = [(-1, -1), (1, -1), (-1, 1), (1, 1)];

/// The shape that [`grow`](crate::FiltersExt::grow) and [`shrink`](crate::FiltersExt::shrink)
/// make of a single sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Shape {
    /// As far to the corners as to the sides.
    Square,
    /// With its corners at the sides.
    Diamond,
    /// An octagon, which is nearly a circle.
    Round,
}

/// Which sample counts.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Extreme {
    Largest,
    Smallest,
}

/// Makes each sample the largest or smallest one around it.
pub(crate) fn extreme(
    mut clip: Clip,
    extreme: Extreme,
    radius: usize,
    shape: Shape,
) -> Result<Clip> {
    let name = match extreme {
        Extreme::Largest => "grow",
        Extreme::Smallest => "shrink",
    };
    if radius > MAX_RADIUS {
        return Err(Error::InvalidArgument {
            filter: name,
            argument: "radius",
            reason: format!("it is {radius}, and {MAX_RADIUS} is the most"),
        });
    }
    for step in 0..radius {
        let has_corners = match shape {
            Shape::Square => true,
            Shape::Diamond => false,
            Shape::Round => !step.is_multiple_of(2),
        };
        let corners: &[_] = if has_corners { &CORNERS } else { &[] };
        let mut formula = Formula::clip(0);
        for &(right, down) in SIDES.iter().chain(corners) {
            let other = Read::clip(0).shifted(right, down);
            formula = match extreme {
                Extreme::Largest => formula.max(other),
                Extreme::Smallest => formula.min(other),
            };
        }
        let output = clip.info().clone();
        let parts = Parts {
            name,
            formulas: &vec![Some(formula); output.plane_count()],
            output,
            kind: Kind::Calculates,
        };
        clip = calculate::apply(vec![clip], parts)?;
    }
    Ok(clip)
}

/// Shows `other` where `mask` is white.
pub(crate) fn merge(clip: Clip, other: Clip, mask: Clip) -> Result<Clip> {
    const NAME: &str = "merge";
    let output = clip.info().clone();
    let own = other.info();
    if (own.shape(), own.frame_count) != (output.shape(), output.frame_count) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "other",
            reason: format!(
                "it has {} frames of {:?}, but the clip has {} of {:?}",
                own.frame_count,
                own.shape(),
                output.frame_count,
                output.shape()
            ),
        });
    }
    let info = mask.info().clone();
    let is_grey = info.layout == PlaneLayout::Grey;
    let needed = (output.width, output.height, output.frame_count);
    let fits = (info.width, info.height, info.frame_count) == needed;
    if !fits || !(is_grey || info.layout == output.layout) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "mask",
            reason: format!(
                "it is {:?} with {} frames of {} by {}, but has to be grey or {:?} with {} of {} by \
                 {}",
                info.layout,
                info.frame_count,
                info.width,
                info.height,
                output.layout,
                output.frame_count,
                output.width,
                output.height
            ),
        });
    }
    let mut clips = vec![clip, other, mask.clone()];
    let mut masks = vec![Read::clip(2); output.plane_count()];
    if is_grey {
        masks.fill(Read::clip(2).plane(0));
        let luma = output.plane_size(0);
        if let Some(size) = output.plane_size(1).filter(|&size| Some(size) != luma) {
            let small = resize::resize(mask, size.width, size.height, ResizeKernel::Bilinear)?;
            clips.push(small);
            masks[1..].fill(Read::clip(3).plane(0));
        }
    }
    let formulas: Vec<Option<Formula>> = masks
        .into_iter()
        .map(|mask| {
            let difference = Formula::clip(1) - Formula::clip(0);
            Some(Formula::clip(0) + difference * share(mask, &info))
        })
        .collect();
    let parts = Parts {
        name: NAME,
        output,
        formulas: &formulas,
        kind: Kind::Calculates,
    };
    calculate::apply(clips, parts)
}

/// How much a mask lets through, from 0 to 1. White is the largest number of its format.
fn share(mask: Read, info: &ClipInfo) -> Formula {
    let white = info.sample.max_value().map_or(255.0, |most| {
        let most = f32::from(most);
        most * 256.0 / (most + 1.0)
    });
    (Formula::from(mask) / white).clamp(0.0, 1.0)
}

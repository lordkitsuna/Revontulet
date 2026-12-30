//! Putting pictures next to each other, and borders around them.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Formula;
use crate::Read;
use crate::calculate;
use crate::calculate::Kind;
use crate::calculate::Parts;
use crate::calculate::Scale;
use crate::chroma_grid;

/// As many as a shader can read.
const MAX_CLIPS: usize = 14;

/// Which way pictures follow each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Direction {
    /// From left to right.
    Across,
    /// From top to bottom.
    Down,
}

/// How many rows and columns [`add_borders`](crate::FiltersExt::add_borders) adds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Borders {
    /// Columns on the left.
    pub left: usize,
    /// Columns on the right.
    pub right: usize,
    /// Rows at the top.
    pub top: usize,
    /// Rows at the bottom.
    pub bottom: usize,
}

/// There is at least one clip.
pub(crate) fn stack(clips: Vec<Clip>, direction: Direction) -> Result<Clip> {
    const NAME: &str = "stack";
    let invalid = |reason| Error::InvalidArgument {
        filter: NAME,
        argument: "others",
        reason,
    };
    if clips.len() > MAX_CLIPS {
        return Err(invalid(format!(
            "there are {} clips in all, and {MAX_CLIPS} are the most",
            clips.len()
        )));
    }
    let mut output = clips[0].info().clone();
    // How long a clip is in the direction, and to the side.
    let sides = |info: &ClipInfo| match direction {
        Direction::Across => (info.width, info.height),
        Direction::Down => (info.height, info.width),
    };
    let step = chroma_grid::subsampling(output.layout);
    let step = match direction {
        Direction::Across => step.width,
        Direction::Down => step.height,
    };
    let mut ends = Vec::with_capacity(clips.len());
    let mut length = 0_usize;
    for (number, clip) in clips.iter().enumerate() {
        let info = clip.info();
        if info.frame_count != output.frame_count {
            return Err(invalid(format!(
                "clip {number}, counted from 0, has {} frames, but the first has {}",
                info.frame_count, output.frame_count
            )));
        }
        let (own, side) = sides(info);
        if (info.sample, info.layout, side) != (output.sample, output.layout, sides(&output).1) {
            return Err(invalid(format!(
                "clip {number}, counted from 0, has the format {:?}, which does not go next to \
                 {:?}",
                info.shape(),
                clips[0].info().shape()
            )));
        }
        if !length.is_multiple_of(step) {
            return Err(invalid(format!(
                "clip {number}, counted from 0, would start at {length}, which is inside of a \
                 chroma sample"
            )));
        }
        length = length
            .checked_add(own)
            .ok_or_else(|| invalid("together they are too large".to_owned()))?;
        ends.push(length);
    }
    match direction {
        Direction::Across => output.width = length,
        Direction::Down => output.height = length,
    }
    output.validate()?;
    let mut formulas = Vec::with_capacity(output.plane_count());
    for plane in 0..output.plane_count() {
        let step = if plane == 0 { 1 } else { step };
        let place = match direction {
            Direction::Across => Formula::column(),
            Direction::Down => Formula::row(),
        };
        let mut formula: Option<Formula> = None;
        for clip in (0..clips.len()).rev() {
            let start = clip.checked_sub(1).map_or(0, |before| ends[before] / step);
            let back = -(start as i32);
            let read = Read::clip(clip);
            let own = Formula::from(match direction {
                Direction::Across => read.shifted(back, 0),
                Direction::Down => read.shifted(0, back),
            });
            // The one of the clips after it otherwise.
            formula = Some(match formula {
                None => own,
                Some(later) => place
                    .is_below((ends[clip] / step) as f32)
                    .choose(own, later),
            });
        }
        formulas.push(formula);
    }
    let parts = Parts {
        name: NAME,
        output,
        formulas: &formulas,
        kind: Kind::Moves,
    };
    calculate::apply(clips, parts)
}

/// `colour` has a number from 0 to 255 for each plane.
pub(crate) fn add_borders(clip: Clip, borders: Borders, colour: [f32; 3]) -> Result<Clip> {
    const NAME: &str = "add_borders";
    let invalid = |reason: String| Error::InvalidArgument {
        filter: NAME,
        argument: "borders",
        reason,
    };
    let inner = clip.info().clone();
    let step = chroma_grid::subsampling(inner.layout);
    for (added, step, name) in [
        (borders.left, step.width, "left"),
        (borders.top, step.height, "top"),
    ] {
        if !added.is_multiple_of(step) {
            let reason = format!("{added} at the {name} is not a multiple of {step}");
            return Err(invalid(reason));
        }
    }
    for (added, size, step, name) in [
        (borders.right, inner.width, step.width, "right"),
        (borders.bottom, inner.height, step.height, "bottom"),
    ] {
        if added > 0 && !size.is_multiple_of(step) {
            let reason = format!("the {name} edge at {size} is inside of a chroma sample");
            return Err(invalid(reason));
        }
    }
    let sum = |parts: [usize; 3]| {
        let sum = parts
            .into_iter()
            .try_fold(0_usize, |sum, part| sum.checked_add(part));
        sum.ok_or_else(|| invalid("the picture would be too large".to_owned()))
    };
    if colour.iter().any(|number| !number.is_finite()) {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "colour",
            reason: format!("it is {colour:?}, which has to be finite"),
        });
    }
    let mut output = inner.clone();
    output.width = sum([borders.left, inner.width, borders.right])?;
    output.height = sum([borders.top, inner.height, borders.bottom])?;
    output.validate()?;
    let mut formulas = Vec::with_capacity(output.plane_count());
    for (plane, colour) in colour.iter().take(output.plane_count()).enumerate() {
        let size = inner.plane_size(plane).expect("the plane exists");
        let (left, top) = match plane {
            0 => (borders.left, borders.top),
            _ => (borders.left / step.width, borders.top / step.height),
        };
        let within = |place: Formula, start: usize, size: usize| {
            let is_after = place.is_at_least(start as f32);
            is_after & place.is_below((start + size) as f32)
        };
        let is_inside =
            within(Formula::column(), left, size.width) & within(Formula::row(), top, size.height);
        let colour = Scale::new(&inner, plane).to_sample(*colour);
        let picture = Read::clip(0).shifted(-(left as i32), -(top as i32));
        formulas.push(Some(is_inside.choose(picture, colour)));
    }
    let parts = Parts {
        name: NAME,
        output,
        formulas: &formulas,
        kind: Kind::Moves,
    };
    calculate::apply(vec![clip], parts)
}

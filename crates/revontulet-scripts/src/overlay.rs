//! Laying one clip over another.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::Borders;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::ResizeKernel;

use crate::levels;

/// How [`overlay`](crate::ScriptsExt::overlay) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct OverlaySettings {
    /// The column of the clip where the overlay begins. Below 0, its first columns are cut off.
    /// Even where U and V have half the columns.
    pub column: isize,
    /// The same for rows.
    pub row: isize,
    /// How much of the overlay shows: all where this is white. It has the overlay's size and
    /// length. By default everything shows.
    pub mask: Option<Clip>,
    /// Multiplies the mask, from 0 to 1. 1 by default.
    pub opacity: f32,
}

impl Default for OverlaySettings {
    fn default() -> Self {
        Self {
            column: 0,
            row: 0,
            mask: None,
            opacity: 1.0,
        }
    }
}

const NAME: &str = "overlay";

fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

/// Where the overlay goes along one side.
struct Side {
    /// Its samples that show.
    shown: Range<usize>,
    before: usize,
    after: usize,
}

/// `None` if nothing shows.
fn side(start: isize, length: usize, whole: usize) -> Option<Side> {
    let cut = start.min(0).unsigned_abs();
    let before = start.max(0).unsigned_abs();
    if cut >= length || before >= whole {
        return None;
    }
    let shown = (length - cut).min(whole - before);
    Some(Side {
        shown: cut..cut + shown,
        before,
        after: whole - before - shown,
    })
}

pub(crate) fn overlay(clip: Clip, over: Clip, settings: &OverlaySettings) -> Result<Clip> {
    let (info, own) = (clip.info().clone(), over.info().clone());
    let numbers = (own.sample, own.layout, own.frame_count);
    if numbers != (info.sample, info.layout, info.frame_count) {
        let reason = format!(
            "it has {} frames of {:?} in {:?}, but the clip {} of {:?} in {:?}",
            own.frame_count, own.layout, own.sample, info.frame_count, info.layout, info.sample
        );
        return Err(invalid("over", reason));
    }
    if !(0.0..=1.0).contains(&settings.opacity) {
        let reason = format!("it is {}, but must be from 0 to 1", settings.opacity);
        return Err(invalid("opacity", reason));
    }
    let steps: [isize; 2] = match info.layout {
        PlaneLayout::Yuv420 => [2, 2],
        PlaneLayout::Yuv422 => [2, 1],
        _ => [1, 1],
    };
    let starts = [("column", settings.column), ("row", settings.row)];
    for ((argument, start), step) in starts.into_iter().zip(steps) {
        if start % step != 0 {
            let reason = format!("it is {start}, which cuts through samples of U and V");
            return Err(invalid(argument, reason));
        }
    }
    // The mask gets the format of the clip.
    let white = levels::mask_white(info.sample);
    let mask = match &settings.mask {
        Some(mask) => {
            let found = mask.info();
            let numbers = (found.width, found.height, found.frame_count);
            if numbers != (own.width, own.height, own.frame_count) {
                let reason = format!(
                    "it has {} frames of {}x{}, but the overlay {} of {}x{}",
                    found.frame_count,
                    found.width,
                    found.height,
                    own.frame_count,
                    own.width,
                    own.height
                );
                return Err(invalid("mask", reason));
            }
            let share = Formula::clip(1) / levels::mask_white(found.sample);
            share.clamp(0.0, 1.0) * settings.opacity * white
        }
        None => Formula::from(settings.opacity * white),
    };
    let sizes = [
        ("over", "width", own.width, steps[0]),
        ("over", "height", own.height, steps[1]),
        ("clip", "width", info.width, steps[0]),
        ("clip", "height", info.height, steps[1]),
    ];
    for (argument, name, length, step) in sizes {
        if length % step.unsigned_abs() != 0 {
            let reason = format!(
                "its {name} is {length}, but has to be even in {:?}",
                info.layout
            );
            return Err(invalid(argument, reason));
        }
    }
    let across = side(settings.column, own.width, info.width);
    let down = side(settings.row, own.height, info.height);
    let (Some(across), Some(down)) = (across, down) else {
        return Ok(clip);
    };
    let luma = over.clone().plane(0)?;
    let mask = luma.calculate(settings.mask.clone(), &PlaneFormulas::all(mask))?;
    let mut borders = Borders::default();
    borders.left = across.before;
    borders.right = across.after;
    borders.top = down.before;
    borders.bottom = down.after;
    let placed = |clip: Clip| {
        let shown = clip.crop(across.shown.clone(), down.shown.clone())?;
        shown.add_borders(borders, [0.0; 3])
    };
    // `merge` would take the mask for U and V from a wider area than each of their samples has,
    // and so mix in what is around the overlay.
    let mask = placed(mask)?;
    let mut clips = vec![placed(over)?, mask.clone()];
    let mixed = |mask| {
        let share = Formula::from(Read::clip(mask).plane(0)) / white;
        Formula::clip(0) + (Formula::clip(1) - Formula::clip(0)) * share
    };
    let luma = info.plane_size(0);
    let colour = match info.plane_size(1).filter(|&size| Some(size) != luma) {
        Some(size) => {
            clips.push(mask.resize(size.width, size.height, ResizeKernel::Mean)?);
            mixed(3)
        }
        None => mixed(2),
    };
    clip.calculate(
        clips,
        &PlaneFormulas::new([Some(mixed(2)), Some(colour.clone()), Some(colour)]),
    )
}

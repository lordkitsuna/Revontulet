//! The settings, and putting the filters together.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use super::changes;
use super::cycles;
use super::cycles::Limits;
use super::kept;
use crate::blocks;
use crate::levels;
use crate::wide;

/// Shown for all three filters.
pub(crate) const NAME: &str = "decimate";

/// How [`decimate`](crate::FieldsExt::decimate) finds the frames to remove.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DecimateSettings {
    /// One of this many frames goes: from 2 to 25, 5 by default.
    pub cycle: usize,
    /// Whether U and V count too. On by default, and always in RGB.
    pub uses_chroma: bool,
    /// Below how much difference a frame is a repetition: in percent of the possible one in
    /// the first plane, in the block that changes most. 1.1 by default. The differences of
    /// the other planes are added, so they can reach more than 100 percent.
    pub duplicate_threshold: f64,
    /// Above how much difference a scene changes, in the same percent of the whole
    /// picture. If a cycle has no repetition, the first frame of a new scene goes. 15 by default.
    pub scene_threshold: f64,
    /// Width of a block: a power of 2 from 4 to 512, 32 by default.
    pub block_width: usize,
    /// Its height, with the same limits and default.
    pub block_height: usize,
    /// Takes the frames of the result from this clip, not from the one that is examined.
    /// Any format and size will do, but it needs as many frames.
    pub output: Option<Clip>,
}

impl Default for DecimateSettings {
    fn default() -> Self {
        Self {
            cycle: 5,
            uses_chroma: true,
            duplicate_threshold: 1.1,
            scene_threshold: 15.0,
            block_width: 32,
            block_height: 32,
            output: None,
        }
    }
}

pub(crate) fn decimate(clip: Clip, settings: &DecimateSettings) -> Result<Clip> {
    let invalid = |argument, reason: String| Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    };
    if !(2..=cycles::LONGEST).contains(&settings.cycle) {
        let reason = format!(
            "it is {}, but must be from 2 to {}",
            settings.cycle,
            cycles::LONGEST
        );
        return Err(invalid("cycle", reason));
    }
    for (argument, percent) in [
        ("duplicate_threshold", settings.duplicate_threshold),
        ("scene_threshold", settings.scene_threshold),
    ] {
        if !(0.0..=100.0).contains(&percent) {
            let reason = format!("it is {percent}, but must be from 0 to 100");
            return Err(invalid(argument, reason));
        }
    }
    let (width, height) = (settings.block_width, settings.block_height);
    blocks::check(NAME, width, height)?;
    let info = clip.info().clone();
    info.validate()?;
    let output = settings.output.clone().unwrap_or_else(|| clip.clone());
    if output.info().frame_count != info.frame_count {
        let reason = format!(
            "it has {} frames, not {}",
            output.info().frame_count,
            info.frame_count
        );
        return Err(invalid("output", reason));
    }
    // A cycle that is not complete stays as it is.
    let cycles = info.frame_count / settings.cycle;
    if cycles == 0 {
        return Ok(output);
    }
    let planes = match info.layout {
        PlaneLayout::Grey => 1,
        PlaneLayout::Rgb => 3,
        _ if settings.uses_chroma => 3,
        _ => 1,
    };
    let highest = levels::highest(info.sample);
    let limits = Limits {
        duplicate: wide::share(settings.duplicate_threshold, highest, width * height),
        scene: wide::share(settings.scene_threshold, highest, info.width * info.height),
    };
    let changes = changes::changes(clip, planes, width, height);
    let cycles = cycles::cycles(changes, settings.cycle, limits);
    Ok(kept::kept(output, cycles, settings.cycle))
}

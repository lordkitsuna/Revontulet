//! Fading from one clip into the next.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

pub(crate) fn crossfade(clip: Clip, next: Clip, frames: usize) -> Result<Clip> {
    let (count, next_count) = (clip.info().frame_count, next.info().frame_count);
    if frames > count.min(next_count) {
        return Err(Error::InvalidArgument {
            filter: "crossfade",
            argument: "frames",
            reason: format!("it is {frames}, but the clips have {count} and {next_count}"),
        });
    }
    if clip.info().shape() != next.info().shape() {
        return Err(Error::InvalidArgument {
            filter: "crossfade",
            argument: "next",
            reason: format!(
                "it has {:?}, but the clip {:?}",
                next.info().shape(),
                clip.info().shape()
            ),
        });
    }
    if frames == 0 {
        return clip.splice([next]);
    }
    let start = count - frames;
    // The first and the last of these already show a bit of both.
    let part = (Formula::frame() + 1.0) / (frames as f32 + 1.0);
    let formula = Formula::clip(0) + (Formula::clip(1) - Formula::clip(0)) * part;
    let faded = clip.clone().trim(start..)?;
    let faded = faded.calculate([next.clone().trim(..frames)?], &PlaneFormulas::all(formula))?;
    let mut parts = Vec::with_capacity(3);
    if start > 0 {
        parts.push(clip.trim(..start)?);
    }
    parts.push(faded);
    if frames < next_count {
        parts.push(next.trim(frames..)?);
    }
    let first = parts.remove(0);
    first.splice(parts)
}

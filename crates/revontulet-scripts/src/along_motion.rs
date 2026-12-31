//! Any filter that looks at frames in a row, along the motion of the picture. After `MCDenoise` of
//! soifunc.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_motion::CompensateSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;

const NAME: &str = "filter_along_motion";

pub(crate) fn filter_along_motion(
    clip: Clip,
    motion: &Motion,
    frames: usize,
    filter: impl FnOnce(Clip) -> Result<Clip>,
) -> Result<Clip> {
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if !(1..=motion.frames()).contains(&frames) {
        let reason = format!(
            "it is {frames}, but must be from 1 to {}, as the motion is known for",
            motion.frames()
        );
        return invalid("frames", reason);
    }
    // For each frame, those around it as they would look now, in their order.
    let moved = |offset: isize| {
        let mut settings = CompensateSettings::default();
        settings.offset = offset;
        clip.clone().compensate(motion, &settings)
    };
    let reach = frames.cast_signed();
    let first = moved(-reach)?;
    let mut others = Vec::with_capacity(2 * frames);
    for offset in 1 - reach..=reach {
        others.push(if offset == 0 {
            clip.clone()
        } else {
            moved(offset)?
        });
    }
    let row = first.interleave(others)?;
    let expected = (row.info().shape(), row.info().frame_count);
    let filtered = filter(row)?;
    let found = (filtered.info().shape(), filtered.info().frame_count);
    if found != expected {
        let reason = format!(
            "it made {} frames of {:?} from {} of {:?}",
            found.1, found.0, expected.1, expected.0
        );
        return invalid("filter", reason);
    }
    let middle = filtered.select_every(2 * frames + 1, &[frames])?;
    // The frames keep what those of the clip state, such as their times.
    clip.calculate([middle], &PlaneFormulas::all(Formula::clip(1)))
}

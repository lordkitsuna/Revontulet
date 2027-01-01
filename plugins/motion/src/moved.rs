//! Filters that use motion.
//!
//! Most take samples from where they were in other frames. What such a filter adds to a sample is
//! a sum over frames and over the blocks that hold the sample, so it can add one frame after the
//! other.

mod between;
mod blurred;
mod choice;
mod followed;
mod mask;
mod plane;
mod plane_rules;
mod samples;
mod settings;
mod shaders;
mod spread;
mod window;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Motion;
pub use between::InterpolateRate;
pub use between::InterpolateSettings;
pub use between::RebuildReason;
pub use between::RebuildSettings;
pub(crate) use between::interpolate;
pub(crate) use between::rebuild_frames;
pub use blurred::MotionBlurSettings;
pub(crate) use blurred::motion_blur;
use followed::Followed;
use followed::Weighting;
pub use mask::MotionMaskKind;
pub use mask::MotionMaskSettings;
pub(crate) use mask::motion_mask;
pub(crate) use samples::Number;
pub use settings::CompensateSettings;
pub use settings::DegrainSettings;

pub(crate) fn degrain(
    name: &'static str,
    clip: Clip,
    around: Clip,
    motion: &Motion,
    settings: &DegrainSettings,
) -> Result<Clip> {
    settings.validate(name)?;
    motion.check(&clip, name, "motion")?;
    let (info, around_info) = (clip.info(), around.info());
    if (info.shape(), info.frame_count) != (around_info.shape(), around_info.frame_count) {
        return Err(Error::invalid_argument(
            name,
            "around",
            format!(
                "it has {} frames of {:?}, but the clip has {} of {:?}",
                around_info.frame_count,
                around_info.shape(),
                info.frame_count,
                info.shape()
            ),
        ));
    }
    let weighting = Weighting::Mean {
        strength: settings.most_difference,
        shares: settings.shares,
    };
    let fields = motion.fields.iter();
    let fields = fields.filter(|field| field.offset.unsigned_abs() <= settings.frames);
    Ok(Followed::clip(
        name,
        [clip, around],
        &motion.blocks,
        fields.collect(),
        weighting,
        settings.most_change,
    ))
}

pub(crate) fn compensate(
    clip: Clip,
    motion: &Motion,
    settings: &CompensateSettings,
) -> Result<Clip> {
    const NAME: &str = "compensate";
    settings.validate(NAME)?;
    motion.check(&clip, NAME, "motion")?;
    let field = motion.field(settings.offset, NAME)?;
    let weighting = Weighting::Replace(settings.most_difference);
    Ok(Followed::clip(
        NAME,
        [clip.clone(), clip],
        &motion.blocks,
        vec![field],
        weighting,
        settings::NO_LIMIT,
    ))
}

//! Filters that take samples from where they were in other frames.
//!
//! What such a filter adds to a sample is a sum over frames and over the blocks that hold the
//! sample, so it can add one frame after the other.

mod between;
mod followed;
mod plane;
mod plane_rules;
mod samples;
mod settings;
mod shaders;
mod window;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::Motion;
pub use between::InterpolateSettings;
pub use between::NewRate;
pub(crate) use between::interpolate;
use followed::Followed;
use followed::Weighting;
pub use settings::CompensateSettings;
pub use settings::DegrainSettings;

pub(crate) fn degrain(clip: Clip, motion: &Motion, settings: &DegrainSettings) -> Result<Clip> {
    const NAME: &str = "degrain";
    settings.validate(NAME)?;
    motion.check(&clip, NAME)?;
    let weighting = Weighting::Mean(settings.strength);
    let fields = motion.fields.iter();
    let fields = fields.filter(|field| field.offset.unsigned_abs() <= settings.frames);
    Ok(Followed::clip(
        NAME,
        clip,
        &motion.blocks,
        fields.collect(),
        weighting,
        settings.limit,
    ))
}

pub(crate) fn compensate(
    clip: Clip,
    motion: &Motion,
    settings: &CompensateSettings,
) -> Result<Clip> {
    const NAME: &str = "compensate";
    settings.validate(NAME)?;
    motion.check(&clip, NAME)?;
    let mut fields = motion.fields.iter();
    let Some(field) = fields.find(|field| field.offset == settings.offset) else {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "offset",
            reason: format!(
                "it is {}, but the motion is known for up to {} frames before and after",
                settings.offset,
                motion.frames()
            ),
        });
    };
    let weighting = Weighting::Replace(settings.most_difference);
    Ok(Followed::clip(
        NAME,
        clip,
        &motion.blocks,
        vec![field],
        weighting,
        settings::NO_LIMIT,
    ))
}

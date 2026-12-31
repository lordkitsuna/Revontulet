//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Result;

use crate::QtgmcSettings;
use crate::qtgmc;

/// Adds filters that are put together from others to [`Clip`].
pub trait ScriptsExt: Sized {
    /// Turns the fields of interlaced video into full frames, one for each field, and removes the
    /// shimmer that is left by simpler ways. It fills in the missing rows with nnedi3, takes the
    /// mean with other frames along the motion, and sharpens the result again.
    ///
    /// Slow, and the best deinterlacer here for most video. It takes some noise away too. For as
    /// many frames as there were, take every second one with `select_every`.
    ///
    /// `order` says which field comes first, whatever the frames state.
    ///
    /// # Errors
    /// If `order` is neither `TopFirst` nor `BottomFirst`, the clip is RGB, its height does not
    /// fit two fields, or a setting is out of range.
    fn qtgmc(self, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip>;
}

impl ScriptsExt for Clip {
    fn qtgmc(self, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
        qtgmc::qtgmc(self, order, settings)
    }
}

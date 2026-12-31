//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Result;

use crate::DehaloAlphaSettings;
use crate::DeringSettings;
use crate::EdgeCleanerSettings;
use crate::FineDehaloSettings;
use crate::QtgmcSettings;
use crate::YahrSettings;
use crate::dehalo;
use crate::qtgmc;

/// Adds filters that are put together from others to [`Clip`].
pub trait ScriptsExt: Sized {
    /// Removes halos around edges, the bright lines that too much sharpening leaves. It works
    /// on the brightness only, and on everything: detail suffers. See
    /// [`fine_dehalo`](Self::fine_dehalo).
    ///
    /// # Errors
    /// If the clip is RGB or a setting is out of range. When rendering, if a frame is
    /// interlaced.
    fn dehalo_alpha(self, settings: &DehaloAlphaSettings) -> Result<Clip>;

    /// The same, but only next to strong edges, such as the lines of animation.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha).
    fn fine_dehalo(self, settings: &FineDehaloSettings) -> Result<Clip>;

    /// Smooths next to edges, where strong compression and some scalers leave ringing. Edges stay
    /// as they are. It works on the brightness only. Known as HQDering.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha), and if `smooth` has another size,
    /// length or format.
    fn dering(self, settings: &DeringSettings) -> Result<Clip>;

    /// Makes the noise next to edges thinner by moving samples towards the edge. It works on the
    /// brightness only.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha).
    fn edge_cleaner(self, settings: &EdgeCleanerSettings) -> Result<Clip>;

    /// "Yet another halo remover": takes away what is left of halos when edges are moved closer
    /// together. For thin halos, and it hardly harms lines. It works on the brightness only.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha).
    fn yahr(self, settings: &YahrSettings) -> Result<Clip>;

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
    fn dehalo_alpha(self, settings: &DehaloAlphaSettings) -> Result<Clip> {
        dehalo::dehalo_alpha(self, settings)
    }

    fn fine_dehalo(self, settings: &FineDehaloSettings) -> Result<Clip> {
        dehalo::fine_dehalo(self, settings)
    }

    fn dering(self, settings: &DeringSettings) -> Result<Clip> {
        dehalo::dering(self, settings)
    }

    fn edge_cleaner(self, settings: &EdgeCleanerSettings) -> Result<Clip> {
        dehalo::edge_cleaner(self, settings)
    }

    fn yahr(self, settings: &YahrSettings) -> Result<Clip> {
        dehalo::yahr(self, settings)
    }

    fn qtgmc(self, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
        qtgmc::qtgmc(self, order, settings)
    }
}

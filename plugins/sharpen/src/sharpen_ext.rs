//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::WarpSharpSettings;
use crate::contrast_adaptive;
use crate::sealed::Sealed;
use crate::warp_sharp;

/// Adds the sharpening filters to [`Clip`]. When rendering, both refuse frames
/// known to be interlaced, as their rows belong to two moments.
pub trait SharpenExt: Sealed + Sized {
    /// Sharpens fine detail more than strong edges, known as CAS. `sharpness`
    /// goes from 0, which still sharpens a little, to 1. 0.5 is a good start. U
    /// and V stay as they are.
    ///
    /// # Errors
    /// If `sharpness` is not from 0 to 1.
    fn contrast_adaptive_sharpen(self, sharpness: f32) -> Result<Clip>;

    /// Makes edges thinner by moving samples towards them, known as aWarpSharp2.
    /// It adds no halos, but strong settings bend fine detail.
    ///
    /// # Errors
    /// If a setting is out of its range, or the clip is RGB. Also, when
    /// rendering, if U and V follow the edges of luma, have fewer samples, and
    /// their location is not stated. 4:2:2 counts as left then. With a
    /// `chroma_depth` of 0 the location does not matter.
    fn warp_sharp(self, settings: &WarpSharpSettings) -> Result<Clip>;
}

impl SharpenExt for Clip {
    fn contrast_adaptive_sharpen(self, sharpness: f32) -> Result<Clip> {
        contrast_adaptive::contrast_adaptive_sharpen(self, sharpness)
    }

    fn warp_sharp(self, settings: &WarpSharpSettings) -> Result<Clip> {
        warp_sharp::warp_sharp(self, settings)
    }
}

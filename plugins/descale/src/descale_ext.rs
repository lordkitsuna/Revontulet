//! The trait that adds the filter to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::DescaleSettings;
use crate::descale;
use crate::sealed::Sealed;

/// Adds `descale` to [`Clip`].
pub trait DescaleExt: Sealed + Sized {
    /// Gives back the picture of this size that was enlarged to this one. It
    /// finds the one whose enlargement comes closest. That only works well if the
    /// kernel and the size are right, and not much happened to the picture since. A
    /// direction that keeps its size stays as it is, unless `area` changes it.
    ///
    /// # Errors
    /// If the size is larger than that of the clip, a setting is out of its range,
    /// or too much was lost to find a way back. For black edges in integer YUV or
    /// grey. Also for 4:2:0 and 4:2:2: convert
    /// those to grey first. When rendering, it refuses frames known to be
    /// interlaced, as their rows belong to two moments.
    fn descale(self, width: usize, height: usize, settings: &DescaleSettings) -> Result<Clip>;
}

impl DescaleExt for Clip {
    fn descale(self, width: usize, height: usize, settings: &DescaleSettings) -> Result<Clip> {
        descale::descale(self, width, height, settings)
    }
}

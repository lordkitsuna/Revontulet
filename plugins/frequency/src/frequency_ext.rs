//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::DfttestSettings;
use crate::dfttest;

/// Adds the filters of this plugin to [`Clip`].
pub trait FrequencyExt: Sized {
    /// Removes noise. It cuts the picture and the frames around it into overlapping blocks,
    /// takes those apart into frequencies in space and time, and weakens the ones that are
    /// no stronger than noise.
    ///
    /// Frames around the current one that are interlaced or state other colours are not
    /// used. The current one takes their place, as it does beyond the ends of the clip.
    ///
    /// # Errors
    /// For settings out of range. Also, when rendering, if a frame is interlaced, as its
    /// rows belong to two moments.
    fn dfttest(self, settings: &DfttestSettings) -> Result<Clip>;
}

impl FrequencyExt for Clip {
    fn dfttest(self, settings: &DfttestSettings) -> Result<Clip> {
        dfttest::dfttest(self, settings)
    }
}

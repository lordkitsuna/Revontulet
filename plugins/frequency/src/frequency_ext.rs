//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::Bm3dSettings;
use crate::CompressBlocksSettings;
use crate::DctFilterSettings;
use crate::DfttestSettings;
use crate::WnnmSettings;
use crate::block_codec;
use crate::bm3d;
use crate::dct_filter;
use crate::dfttest;
use crate::sealed::Sealed;
use crate::wnnm;

/// Adds the filters of this plugin to [`Clip`].
pub trait FrequencyExt: Sealed + Sized {
    /// Removes noise. For each block of 8x8 samples it finds those most alike, in the frame
    /// and the ones around it, and removes the weak frequencies of all of them together.
    ///
    /// It is best run twice, the second time with the first result as
    /// [`basic`](Bm3dSettings::basic).
    ///
    /// Frames around the current one that are interlaced or state other colours are not
    /// used.
    ///
    /// # Errors
    /// For settings out of range, planes smaller than a block, and a basic clip that does
    /// not fit. Also, when rendering, if a frame is interlaced, as its rows belong to two
    /// moments.
    fn bm3d(self, settings: &Bm3dSettings) -> Result<Clip>;

    /// Damages the picture as a keyframe of MPEG-2 or a JPEG picture does: with edges between
    /// blocks of 8x8 samples, and ringing and dots around edges. Made for testing filters that
    /// remove these. The result has steps of 8 bits in every format, as these codecs have.
    ///
    /// # Errors
    /// If the clip is RGB or a setting is out of its range. Also, when rendering, if a frame is
    /// interlaced, as its rows belong to two moments.
    fn compress_blocks(self, settings: &CompressBlocksSettings) -> Result<Clip>;

    /// Weakens frequencies in blocks of 8x8 samples, as JPEG and older video codecs have them.
    /// The blocks do not overlap, so strong changes make their edges visible.
    ///
    /// # Errors
    /// For factors out of range. Also, when rendering, if a frame is interlaced, as its rows
    /// belong to two moments.
    fn dct_filter(self, settings: &DctFilterSettings) -> Result<Clip>;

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

    /// Removes noise. As [`bm3d`](Self::bm3d) it finds those blocks of 8x8 samples that are most
    /// alike, but then keeps only what is strong in several of them at once, by weighted nuclear
    /// norm minimization. That leaves fewer patterns behind.
    ///
    /// Frames around the current one that are interlaced or state other colours are not
    /// used.
    ///
    /// # Errors
    /// For settings out of range, planes smaller than a block, and a basic clip that does
    /// not fit. Also, when rendering, if a frame is interlaced, as its rows belong to two
    /// moments.
    fn wnnm(self, settings: &WnnmSettings) -> Result<Clip>;
}

impl FrequencyExt for Clip {
    fn bm3d(self, settings: &Bm3dSettings) -> Result<Clip> {
        bm3d::bm3d(self, settings)
    }

    fn compress_blocks(self, settings: &CompressBlocksSettings) -> Result<Clip> {
        block_codec::compress_blocks(self, settings)
    }

    fn dct_filter(self, settings: &DctFilterSettings) -> Result<Clip> {
        dct_filter::dct_filter(self, settings)
    }

    fn dfttest(self, settings: &DfttestSettings) -> Result<Clip> {
        dfttest::dfttest(self, settings)
    }

    fn wnnm(self, settings: &WnnmSettings) -> Result<Clip> {
        wnnm::wnnm(self, settings)
    }
}

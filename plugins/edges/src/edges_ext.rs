//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::DeblockSettings;
use crate::EdgeMaskSettings;
use crate::MosquitoNoiseSettings;
use crate::deblock;
use crate::edge_mask;
use crate::mosquito_noise;
use crate::sealed::Sealed;

/// Adds the filters of this crate to [`Clip`]. When rendering, they refuse frames
/// known to be interlaced, as their rows belong to two moments.
pub trait EdgesExt: Sealed + Sized {
    /// Smooths the edges between blocks of 4x4 samples that compression leaves,
    /// with the filter of H.264. Crop only by multiples of 4 before this, or 8
    /// where U and V have half the size.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn deblock(self, settings: &DeblockSettings) -> Result<Clip>;

    /// Removes mosquito noise: the restless dots around edges that strong compression leaves. Each
    /// sample is smoothed along the line through it that is most even, so edges stay sharp.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn remove_mosquito_noise(self, settings: &MosquitoNoiseSettings) -> Result<Clip>;

    /// Shows how strong edges are, in each plane on its own: 0 where there are
    /// none. Known as TCanny with `mode=1`.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn edge_mask(self, settings: &EdgeMaskSettings) -> Result<Clip>;

    /// Finds thin, connected edges, in each plane on its own: white on edges and 0
    /// elsewhere. Known as TCanny with `mode=0`. An edge starts where it is at
    /// least as strong as `high`, and goes on while it is at least as strong as
    /// `low`, both in steps of 8-bit video. 8 and 1 are a good start. The last
    /// step always runs on the CPU.
    ///
    /// # Errors
    /// If a setting is out of its range, `high` is not finite, `low` is not above 0 or is
    /// above `high`,
    /// or the operator is [`EdgeOperator::Kirsch`](crate::EdgeOperator::Kirsch).
    fn canny(self, settings: &EdgeMaskSettings, high: f32, low: f32) -> Result<Clip>;
}

impl EdgesExt for Clip {
    fn deblock(self, settings: &DeblockSettings) -> Result<Clip> {
        deblock::deblock(self, settings)
    }

    fn remove_mosquito_noise(self, settings: &MosquitoNoiseSettings) -> Result<Clip> {
        mosquito_noise::remove_mosquito_noise(self, settings)
    }

    fn edge_mask(self, settings: &EdgeMaskSettings) -> Result<Clip> {
        edge_mask::edge_mask(self, settings)
    }

    fn canny(self, settings: &EdgeMaskSettings, high: f32, low: f32) -> Result<Clip> {
        edge_mask::canny(self, settings, high, low)
    }
}

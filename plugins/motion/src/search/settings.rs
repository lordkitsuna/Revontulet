//! The settings of the search.

use revontulet_api::Error;
use revontulet_api::Result;

/// Motion can be known for frames that are this far apart.
pub(crate) const MOST_FRAMES: usize = 6;

/// How [`find_motion`](crate::MotionExt::find_motion) looks for motion.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MotionSearchSettings {
    /// How many frames before and after each one to look at, from 1 to 6. 1 by default.
    pub frames: usize,
    /// How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones
    /// are surer, and small ones follow small things.
    pub block_size: usize,
    /// How many of those samples the next block shares, up to half of them. An even number, 4
    /// by default. More hides the borders between blocks, and takes longer.
    pub overlap: usize,
    /// How exact the vectors are. `Half` by default.
    pub precision: MotionPrecision,
    /// How much a block should move as those around it, from 0 to 256. 16 by default: a vector
    /// that is one sample off costs as much as a difference of 16 steps of 8-bit video, added
    /// up over 64 samples.
    pub smoothness: u16,
    /// Blocks that differ by more than this count as changed, up to 16384. This is a sum over
    /// 64 samples, in steps of 8-bit video. 400 by default.
    pub scene_difference: u16,
    /// If more than this share of the blocks has changed, the frames show different scenes,
    /// and there is no motion between them. From 0 to 1, and 0.5 by default.
    pub scene_share: f32,
}

/// How [`refine_motion`](crate::MotionExt::refine_motion) improves motion. The settings are those
/// of [`MotionSearchSettings`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MotionRefineSettings {
    /// How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. It can be
    /// smaller or larger than before.
    pub block_size: usize,
    /// How many of those samples the next block shares, up to half of them. An even number, 4
    /// by default.
    pub overlap: usize,
    /// How exact the vectors are. `Half` by default.
    pub precision: MotionPrecision,
    /// How much a block should move as was known, from 0 to 256. 16 by default.
    pub smoothness: u16,
    /// Blocks that differ by more than this count as changed, up to 16384. 400 by default.
    pub scene_difference: u16,
    /// If more than this share of the blocks has changed, the frames show different scenes.
    /// From 0 to 1, and 0.5 by default. Where the known motion found another scene already, all
    /// blocks count as changed. With 1 there are never other scenes.
    pub scene_share: f32,
}

/// How exact vectors are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MotionPrecision {
    /// Whole samples. The fastest.
    Whole,
    /// Halves of a sample.
    Half,
    /// Quarters of a sample.
    Quarter,
}

impl MotionPrecision {
    /// How far to look around a vector, in quarters of a sample, one step after the other.
    pub(super) fn steps(self) -> &'static [i32] {
        match self {
            Self::Whole => &[],
            Self::Half => &[2],
            Self::Quarter => &[2, 1],
        }
    }
}

impl Default for MotionSearchSettings {
    fn default() -> Self {
        Self {
            frames: 1,
            block_size: 8,
            overlap: 4,
            precision: MotionPrecision::Half,
            smoothness: 16,
            scene_difference: 400,
            scene_share: 0.5,
        }
    }
}

impl Default for MotionRefineSettings {
    fn default() -> Self {
        let MotionSearchSettings {
            block_size,
            overlap,
            precision,
            smoothness,
            scene_difference,
            scene_share,
            ..
        } = MotionSearchSettings::default();
        Self {
            block_size,
            overlap,
            precision,
            smoothness,
            scene_difference,
            scene_share,
        }
    }
}

impl MotionRefineSettings {
    /// For motion that is known for so many frames before and after.
    pub(super) fn search(&self, frames: usize) -> MotionSearchSettings {
        MotionSearchSettings {
            frames,
            block_size: self.block_size,
            overlap: self.overlap,
            precision: self.precision,
            smoothness: self.smoothness,
            scene_difference: self.scene_difference,
            scene_share: self.scene_share,
        }
    }
}

impl MotionSearchSettings {
    pub(super) fn validate(&self, filter: &'static str) -> Result<()> {
        let invalid =
            |argument, reason: String| Err(Error::invalid_argument(filter, argument, reason));
        if !(1..=MOST_FRAMES).contains(&self.frames) {
            let reason = format!("it is {}, but must be from 1 to {MOST_FRAMES}", self.frames);
            return invalid("frames", reason);
        }
        if ![4, 8, 16, 32].contains(&self.block_size) {
            let reason = format!("it is {}, but must be 4, 8, 16 or 32", self.block_size);
            return invalid("block_size", reason);
        }
        let most = self.block_size / 2;
        if self.overlap > most || !self.overlap.is_multiple_of(2) {
            let reason = format!(
                "it is {}, but must be even and at most {most}",
                self.overlap
            );
            return invalid("overlap", reason);
        }
        if self.smoothness > 256 {
            let reason = format!("it is {}, but must be at most 256", self.smoothness);
            return invalid("smoothness", reason);
        }
        if self.scene_difference > 16_384 {
            let reason = format!("it is {}, but must be at most 16384", self.scene_difference);
            return invalid("scene_difference", reason);
        }
        if !(0.0..=1.0).contains(&self.scene_share) {
            let reason = format!("it is {}, but must be from 0 to 1", self.scene_share);
            return invalid("scene_share", reason);
        }
        Ok(())
    }
}

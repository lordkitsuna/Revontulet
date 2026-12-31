//! The settings of the filters that follow motion.

use revontulet_api::Error;
use revontulet_api::Result;

/// How [`degrain`](crate::MotionExt::degrain) and
/// [`degrain_with`](crate::MotionExt::degrain_with) remove noise.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DegrainSettings {
    /// For each plane: a block that differs this much does not count, and one that differs
    /// less counts more. This is a sum over 64 samples of all planes, in steps of 8-bit video.
    /// From 0 to 16384, and 400 by default. 0 leaves a plane as it is.
    pub strength: [f32; 3],
    /// How many frames before and after each one to use at most, of those that the motion is
    /// known for. 6 by default, so all of them.
    pub frames: usize,
    /// How much a block that does not differ at all counts, first for the frames next to this
    /// one, then for those after them, and so on. The block itself counts 1. From 0 to 100, and
    /// 1 by default, which removes the most noise. With smaller numbers farther away, moving
    /// things stay clearer: `[4.0 / 6.0, 1.0 / 6.0, 0.0, 0.0, 0.0, 0.0]` is a binomial blur
    /// over five frames.
    pub shares: [f32; 6],
    /// How much a sample may change at most, in steps of 8-bit video. 255, the default, allows
    /// everything.
    pub limit: f32,
}

/// What [`compensate`](crate::MotionExt::compensate) shows.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CompensateSettings {
    /// Which frame to move, counted from this one: -1, the default, is the one before, and 1
    /// is the next one.
    pub offset: isize,
    /// Blocks that differ this much or more are taken from this frame instead. This is a sum
    /// over 64 samples of all planes, in steps of 8-bit video, from 0 to 16384. 10000 by
    /// default.
    pub most_difference: f32,
}

pub(super) const NO_LIMIT: f32 = 255.0;

const MOST_SHARE: f32 = 100.0;

impl Default for DegrainSettings {
    fn default() -> Self {
        Self {
            strength: [400.0; 3],
            frames: 6,
            shares: [1.0; 6],
            limit: NO_LIMIT,
        }
    }
}

impl Default for CompensateSettings {
    fn default() -> Self {
        Self {
            offset: -1,
            most_difference: 10_000.0,
        }
    }
}

impl DegrainSettings {
    pub(super) fn validate(&self, filter: &'static str) -> Result<()> {
        for strength in self.strength {
            check_sum(filter, "strength", strength)?;
        }
        if !(1..=6).contains(&self.frames) {
            return Err(Error::InvalidArgument {
                filter,
                argument: "frames",
                reason: format!("it is {}, but must be from 1 to 6", self.frames),
            });
        }
        for share in self.shares {
            if !(0.0..=MOST_SHARE).contains(&share) {
                return Err(Error::InvalidArgument {
                    filter,
                    argument: "shares",
                    reason: format!("one is {share}, but they must be from 0 to {MOST_SHARE}"),
                });
            }
        }
        if !(0.0..=NO_LIMIT).contains(&self.limit) {
            return Err(Error::InvalidArgument {
                filter,
                argument: "limit",
                reason: format!("it is {}, but must be from 0 to 255", self.limit),
            });
        }
        Ok(())
    }
}

impl CompensateSettings {
    pub(super) fn validate(&self, filter: &'static str) -> Result<()> {
        check_sum(filter, "most_difference", self.most_difference)
    }
}

/// 64 samples cannot differ by more than 16384.
fn check_sum(filter: &'static str, argument: &'static str, sum: f32) -> Result<()> {
    if (0.0..=16_384.0).contains(&sum) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter,
        argument,
        reason: format!("it is {sum}, but must be from 0 to 16384"),
    })
}

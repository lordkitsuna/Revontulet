//! The settings of `interpolate` and `rebuild_frames`.

use revontulet_api::Error;
use revontulet_api::Rational;
use revontulet_api::Result;

use crate::times;

/// How [`interpolate`](crate::MotionExt::interpolate) changes the number of frames.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct InterpolateSettings {
    /// The new frame rate. Twice that of the clip by default.
    pub rate: InterpolateRate,
}

/// A new frame rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum InterpolateRate {
    /// So many times as many frames, up to 100. With less than 1 there are fewer, some of them
    /// still between two.
    Times(Rational),
    /// So many frames per second. The clip needs to have a constant frame rate, and at most 100
    /// times as many frames are made.
    Exactly(Rational),
}

/// What is wrong with the frames that [`rebuild_frames`](crate::MotionExt::rebuild_frames) makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum RebuildReason {
    /// Nothing of them can be used. They are never looked at. Their times come from the frames
    /// around them, and where those do not go together, the nearer one is shown.
    #[default]
    Damaged,
    /// They only repeat the picture of the last frame that is not listed. The times they state are
    /// right, and where the frames around them do not go together, they stay as they are.
    Repeated,
}

/// Which frames [`rebuild_frames`](crate::MotionExt::rebuild_frames) makes anew.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct RebuildSettings {
    /// Their numbers, counted from 0, in any order. None by default.
    pub numbers: Vec<usize>,
    /// What is wrong with them. `Damaged` by default.
    pub reason: RebuildReason,
}

impl Default for InterpolateSettings {
    fn default() -> Self {
        Self {
            rate: InterpolateRate::Times(Rational::new(2, 1)),
        }
    }
}

impl InterpolateSettings {
    /// How many times as many frames there are, in lowest terms.
    pub(super) fn times(&self, rate: Option<Rational>) -> Result<Rational> {
        let invalid = |argument, reason: String| {
            Err(Error::invalid_argument(
                super::interpolated::NAME,
                argument,
                reason,
            ))
        };
        let found = match self.rate {
            InterpolateRate::Times(times) => times.reduced(),
            InterpolateRate::Exactly(wanted) => {
                let Some(rate) = rate else {
                    let reason = "it has no constant frame rate, so say how many times as many \
                                  frames to make";
                    return invalid("clip", reason.to_owned());
                };
                times::divided(wanted, rate)
            }
        };
        let is_possible = |times: &Rational| {
            let most = times.denominator.saturating_mul(100);
            times.numerator > 0 && times.numerator <= most
        };
        match found.filter(is_possible) {
            Some(times) => Ok(times),
            None => invalid(
                "rate",
                format!(
                    "{:?} must give more than 0 and at most 100 times as many frames",
                    self.rate
                ),
            ),
        }
    }
}

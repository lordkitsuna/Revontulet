//! Hiding the steps between integer values.

use std::sync::Arc;

use revontulet_api::SampleFormat;

use crate::resampler::PLAIN_ROUNDING;

/// How to round to integers. Values that need no rounding never change, and
/// 16-bit output is never dithered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Dither {
    /// To the nearest value. Smooth areas may show steps.
    None,
    /// Up or down in a fixed pattern of 8x8 samples, so that the average is
    /// right. Hides steps, and is the same in every frame.
    #[default]
    Ordered,
}

impl Dither {
    /// What to add to the samples of row `y`, repeating along the row.
    pub(crate) fn row(self, sample: SampleFormat, y: usize) -> [f32; 8] {
        let mut row = PLAIN_ROUNDING;
        let is_exact = matches!(sample, SampleFormat::U16 | SampleFormat::F32);
        if self == Self::Ordered && !is_exact {
            for (x, value) in row.iter_mut().enumerate() {
                // From just above -0.5 to just below 0.5.
                *value = (f32::from(rank(x, y % 8)) + 0.5) / 64.0 - 0.5;
            }
        }
        row
    }

    /// What to add to each square of 8x8 samples, row by row.
    pub(crate) fn square(self, sample: SampleFormat) -> Arc<[f32]> {
        (0..8).flat_map(|y| self.row(sample, y)).collect()
    }
}

/// The place of a sample in Bayer's 8x8 pattern, from 0 to 63: the bits of
/// `x ^ y` and `y` in turn, lowest first.
fn rank(x: usize, y: usize) -> u8 {
    let mut rank = 0;
    for bit in 0..3 {
        let mixed = u8::from((x ^ y) >> bit & 1 == 1);
        let down = u8::from(y >> bit & 1 == 1);
        rank = rank << 2 | mixed << 1 | down;
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rank_appears_once() {
        let mut found: Vec<u8> = (0..64).map(|n| rank(n % 8, n / 8)).collect();
        found.sort_unstable();
        assert_eq!(found, (0..64).collect::<Vec<u8>>());
    }

    #[test]
    fn neighbours_are_far_apart() {
        assert_eq!(
            [rank(0, 0), rank(1, 0), rank(0, 1), rank(1, 1)],
            [0, 32, 48, 16]
        );
    }
}

//! The nine directions, and how much two rows differ along them.

use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::smoothed::Smoothed;
use crate::kept::Kept;

/// Which samples of the rows above and below belong together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    /// The one that is so many samples to the right above, and so many to the left below.
    Whole(isize),
    /// The same, but a point between samples: most of the one in the middle, and some of the
    /// one so many to the right.
    Between(isize),
}

/// If several differ equally little, the first one is taken.
pub(crate) const DIRECTIONS: [Direction; 9] = [
    Direction::Whole(0),
    Direction::Between(1),
    Direction::Between(-1),
    Direction::Whole(1),
    Direction::Whole(-1),
    Direction::Whole(2),
    Direction::Whole(-2),
    Direction::Whole(3),
    Direction::Whole(-3),
];

/// Differences are whole numbers of this many levels to a step of 8-bit video.
const LEVELS: i32 = 64;
/// The largest level of a float, and the opposite of the smallest one.
pub(crate) const MAX_LEVEL: f32 = 32_000.0;

/// How samples become levels.
pub(crate) struct Levels {
    /// The largest sample of whole numbers.
    most: Option<u16>,
    /// One step of the sample format is `2^shift` levels.
    shift: i32,
}

/// Samples to calculate with as the original does.
pub(crate) trait Exact: Sample {
    fn level(self, shift: i32) -> i32;

    /// The mean. Whole numbers are rounded, and up if it is in the middle.
    fn mean(self, other: Self) -> Self;

    /// `(4 a + 5 b - c) / 8`. Whole numbers are rounded down and held to `0..=most`.
    fn between(a: Self, b: Self, c: Self, most: u16) -> Self;
}

impl Exact for u8 {
    fn level(self, shift: i32) -> i32 {
        i32::from(self) << shift
    }

    fn mean(self, other: Self) -> Self {
        self.midpoint(other) + ((self ^ other) & 1)
    }

    fn between(a: Self, b: Self, c: Self, _most: u16) -> Self {
        between([a, b, c].map(i32::from), Self::MAX.into()) as Self
    }
}

impl Exact for u16 {
    fn level(self, shift: i32) -> i32 {
        if shift < 0 {
            i32::from(self) >> -shift
        } else {
            i32::from(self) << shift
        }
    }

    fn mean(self, other: Self) -> Self {
        self.midpoint(other) + ((self ^ other) & 1)
    }

    fn between(a: Self, b: Self, c: Self, most: u16) -> Self {
        between([a, b, c].map(i32::from), most.into()) as Self
    }
}

impl Exact for f32 {
    fn level(self, _shift: i32) -> i32 {
        // As in the shader, where a clamp of what is no number can give anything.
        if self.is_nan() {
            return 0;
        }
        let level = (self * 255.0 * LEVELS as Self + 0.5).floor();
        level.clamp(-MAX_LEVEL, MAX_LEVEL) as i32
    }

    fn mean(self, other: Self) -> Self {
        (self + other) * 0.5
    }

    fn between(a: Self, b: Self, c: Self, _most: u16) -> Self {
        (a * 4.0 + b * 5.0 - c) * 0.125
    }
}

fn between([a, b, c]: [i32; 3], most: i32) -> i32 {
    ((a * 4 + b * 5 - c) >> 3).clamp(0, most)
}

/// The sample `offset` to the right of `x`. Beyond the edges the last one repeats.
#[inline]
fn beside<T: Copy>(row: &[T], x: usize, offset: isize) -> T {
    row[x.saturating_add_signed(offset).min(row.len() - 1)]
}

impl Direction {
    /// The mean of the rows above and below in this direction.
    pub(crate) fn mean<T: Exact>(self, [above, below]: [&[T]; 2], x: usize, most: u16) -> T {
        match self {
            Self::Whole(offset) => beside(above, x, offset).mean(beside(below, x, -offset)),
            Self::Between(offset) => {
                let point = |row, offset| {
                    let (near, far) = (beside(row, x, offset), beside(row, x, -offset));
                    T::between(near, row[x], far, most)
                };
                point(above, offset).mean(point(below, -offset))
            }
        }
    }
}

impl Levels {
    pub(crate) fn new(sample: SampleFormat) -> Self {
        // 8 bits have 256 steps, so 14 bits have one for each level.
        let shift = |most: u16| 14 - (u16::BITS - most.leading_zeros()) as i32;
        Self {
            most: sample.max_value(),
            shift: sample.max_value().map_or(0, shift),
        }
    }

    /// Smoothed differences are rounded down to a multiple of `2^shift` levels: a whole step
    /// of the sample format, as in the original.
    pub(crate) fn shift(&self) -> i32 {
        self.shift.max(0)
    }

    /// The level of a sample.
    pub(crate) fn level<T: Exact>(&self, sample: T) -> i32 {
        sample.level(self.shift)
    }

    /// The largest smoothed difference that a strength allows, in such multiples.
    pub(crate) fn limit(&self, strength: f32) -> i32 {
        let steps = strength * 21.0 / 16.0;
        (steps * (LEVELS >> self.shift()) as f32).floor() as i32
    }

    /// The largest level that points between samples can have, and the smallest one.
    fn range(&self) -> (i32, i32) {
        match self.most {
            Some(most) => (0, most.level(self.shift)),
            None => (i32::MIN, i32::MAX),
        }
    }

    /// Writes how much the rows on both sides of each gap differ in this direction.
    pub(crate) fn differences<T: Exact>(
        &self,
        direction: Direction,
        kept: &Kept<'_, T>,
        to: &mut Smoothed,
    ) {
        let (lowest, highest) = self.range();
        // The points of a row on this direction, as levels.
        let points = |row: &[T], offset: isize, points: &mut Vec<i32>| {
            points.clear();
            let level = |x, offset| beside(row, x, offset).level(self.shift);
            match direction {
                Direction::Whole(_) => points.extend((0..row.len()).map(|x| level(x, offset))),
                Direction::Between(_) => points.extend((0..row.len()).map(|x| {
                    let sum = level(x, offset) * 4 + level(x, 0) * 5 - level(x, -offset);
                    (sum >> 3).clamp(lowest, highest)
                })),
            }
        };
        let (Direction::Whole(offset) | Direction::Between(offset)) = direction;
        let (mut above, mut below) = (Vec::new(), Vec::new());
        for (rows, to) in kept.rows.windows(2).zip(to.numbers_mut()) {
            points(rows[0], offset, &mut above);
            points(rows[1], -offset, &mut below);
            for (to, (above, below)) in to.iter_mut().zip(above.iter().zip(&below)) {
                *to = (above - below).abs();
            }
        }
    }

    /// The same for shaders: `level(sample)` is a function for this format, and
    /// `between_levels(a, b, c)` one for points between samples.
    pub(crate) fn text(&self) -> String {
        let level = match (self.most, self.shift) {
            (None, _) => format!(
                "select(i32(clamp(floor(sample * {:?} + 0.5), -{MAX_LEVEL:?}, {MAX_LEVEL:?})), 0, \
                 (bitcast<u32>(sample) & 0x7fffffffu) > 0x7f800000u)",
                255.0 * LEVELS as f32
            ),
            (_, shift) if shift < 0 => format!("i32(sample) >> {}u", -shift),
            (_, shift) => format!("i32(sample) << {shift}u"),
        };
        let mut point = "(4 * a + 5 * b - c) >> 3u".to_owned();
        if self.most.is_some() {
            point = format!("clamp({point}, 0, {})", self.range().1);
        }
        format!(
            "
fn level(sample: f32) -> i32 {{ return {level}; }}
fn between_levels(a: i32, b: i32, c: i32) -> i32 {{ return {point}; }}
"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The original turns numbers below 0 into the largest one.
    #[test]
    fn points_between_samples_stay_in_the_range() {
        assert_eq!(u8::between(0, 0, 255, 255), 0);
        assert_eq!(u8::between(255, 255, 0, 255), 255);
        assert_eq!(u16::between(1023, 1023, 0, 1023), 1023);
        assert_eq!(u16::between(100, 200, 300, 1023), 137);
    }
}

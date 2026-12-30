//! The picture in several sizes.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::settings::SearchSettings;
use crate::blocks::Blocks;

/// The largest sample while searching: that of 12 bits. Then the sum of a block's differences
/// still fits a float exactly.
pub(super) const MOST: i32 = 4095;

/// There are never more sizes than this.
const MOST_LEVELS: usize = 7;

/// How far to look in the smallest picture.
pub(super) const REACH: i32 = 6;

/// How often blocks try the vectors of their neighbours. In the full size, which is number 0,
/// mistakes are not corrected any more.
pub(super) fn rounds(number: usize) -> usize {
    if number == 0 { 3 } else { 2 }
}

/// The sizes, from the largest to the smallest.
pub(super) struct Plan {
    pub levels: Vec<Size>,
}

pub(super) struct Size {
    pub width: usize,
    pub height: usize,
    pub blocks: Blocks,
}

impl Plan {
    pub(super) fn new(settings: &SearchSettings, width: usize, height: usize) -> Self {
        let size = |width, height| Size {
            width,
            height,
            blocks: Blocks::new(settings.block_size, settings.overlap, width, height),
        };
        let mut levels = vec![size(width, height)];
        let (mut width, mut height) = (width.div_ceil(2), height.div_ceil(2));
        while width.min(height) >= 2 * settings.block_size && levels.len() < MOST_LEVELS {
            levels.push(size(width, height));
            (width, height) = (width.div_ceil(2), height.div_ceil(2));
        }
        Self { levels }
    }
}

/// One size of a picture, in 12 bits.
pub(super) struct Level {
    pub width: usize,
    pub height: usize,
    samples: Vec<u16>,
}

impl Level {
    pub(super) fn all(frame: &Frame, plan: &Plan) -> Result<Vec<Self>> {
        let first = match frame.shape().sample {
            SampleFormat::U8 => Self::read(frame, |sample: u8| i32::from(sample) << 4)?,
            // Times a power of two, which no GPU rounds in another way.
            SampleFormat::F32 => Self::read(frame, |sample: f32| {
                ((sample.clamp(0.0, 1.0) * (MOST + 1) as f32) as i32).min(MOST)
            })?,
            format => {
                let bits = u16::BITS - format.max_value().unwrap_or(u16::MAX).leading_zeros();
                Self::read(frame, |sample: u16| {
                    let sample = i32::from(sample);
                    let sample = if bits > 12 {
                        sample >> (bits - 12)
                    } else {
                        sample << (12 - bits)
                    };
                    sample.min(MOST)
                })?
            }
        };
        Ok(Self::smaller(first, plan))
    }

    /// Adds the smaller sizes.
    fn smaller(first: Self, plan: &Plan) -> Vec<Self> {
        let mut levels = vec![first];
        for size in &plan.levels[1..] {
            let larger = &levels[levels.len() - 1];
            let halved = Self::made(size.width, size.height, |x, y| {
                let sum = larger.at(2 * x, 2 * y)
                    + larger.at(2 * x + 1, 2 * y)
                    + larger.at(2 * x, 2 * y + 1)
                    + larger.at(2 * x + 1, 2 * y + 1);
                (sum + 2) >> 2
            });
            levels.push(halved);
        }
        levels
    }

    fn read<T: Sample>(frame: &Frame, convert: impl Fn(T) -> i32) -> Result<Self> {
        let shape = frame.shape();
        let mut samples = Vec::with_capacity(shape.width * shape.height);
        for row in frame.rows::<T>(0)? {
            samples.extend(row.iter().map(|&sample| stored(convert(sample))));
        }
        Ok(Self {
            width: shape.width,
            height: shape.height,
            samples,
        })
    }

    fn made(width: usize, height: usize, make: impl Fn(isize, isize) -> i32) -> Self {
        let mut samples = Vec::with_capacity(width * height);
        for y in 0..height as isize {
            samples.extend((0..width as isize).map(|x| stored(make(x, y))));
        }
        Self {
            width,
            height,
            samples,
        }
    }

    #[cfg(test)]
    pub(super) fn grey(width: usize, height: usize) -> Self {
        Self::made(width, height, |_, _| MOST / 2)
    }

    /// Beyond the edges the last sample repeats.
    #[inline]
    pub(super) fn at(&self, x: isize, y: isize) -> i32 {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.samples[y * self.width + x].into()
    }

    /// `count` samples of a row, if all of them are in the picture.
    pub(super) fn part(&self, x: isize, y: isize, count: usize) -> Option<&[u16]> {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        if x + count > self.width || y >= self.height {
            return None;
        }
        Some(&self.samples[y * self.width + x..][..count])
    }

    /// The picture with a sample between each two, in both directions. Sample `x` becomes
    /// sample `2 * x`, and the last one stays the last, so that it repeats beyond the edge here
    /// too.
    pub(super) fn doubled(&self) -> Self {
        let wide = Self::made(2 * self.width - 1, self.height, |x, y| {
            if x % 2 == 0 {
                self.at(x / 2, y)
            } else {
                between([-1, 0, 1, 2].map(|right| self.at(x / 2 + right, y)))
            }
        });
        Self::made(2 * self.width - 1, 2 * self.height - 1, |x, y| {
            if y % 2 == 0 {
                wide.at(x, y / 2)
            } else {
                between([-1, 0, 1, 2].map(|down| wide.at(x, y / 2 + down)))
            }
        })
    }
}

/// All samples are from 0 to [`MOST`].
fn stored(sample: i32) -> u16 {
    sample as u16
}

/// The value halfway between the second and the third sample, on a cubic curve.
fn between(samples: [i32; 4]) -> i32 {
    let [a, b, c, d] = samples;
    ((9 * (b + c) - a - d + 8) >> 4).clamp(0, MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halfway_is_on_a_cubic_curve() {
        // (9 * (200 + 300) - 100 - 700 + 8) / 16 = 231.75
        assert_eq!(between([100, 200, 300, 700]), 231);
        assert_eq!(between([MOST, 0, 0, MOST]), 0);
        assert_eq!(between([0, MOST, MOST, 0]), MOST);
    }

    #[test]
    fn halving_rounds_the_mean_of_four() {
        let settings = SearchSettings {
            block_size: 4,
            overlap: 0,
            ..SearchSettings::default()
        };
        let plan = Plan::new(&settings, 16, 16);
        let first = Level::made(16, 16, |x, y| (x % 2 + 2 * (y % 2)) as i32);
        let levels = Level::smaller(first, &plan);
        // The mean of 0, 1, 2 and 3 is 1.5.
        assert_eq!((levels.len(), levels[1].at(3, 3)), (2, 2));
        assert_eq!(levels[1].at(-5, 99), 2);
    }
}

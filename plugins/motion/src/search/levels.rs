//! The picture in several sizes.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::settings::MotionSearchSettings;
use crate::blocks;
use crate::blocks::Blocks;

/// The largest sample while searching: that of 12 bits. Then the sum of a block's differences
/// still fits a float exactly.
pub(crate) const MOST: i32 = 4095;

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
    /// How many times larger a picture is than the one that its first vectors are of: 2 if they
    /// are of the smaller picture, and 1 if they were known before. That goes for how long they
    /// are, and for how many blocks share one.
    pub growth: i32,
}

pub(super) struct Size {
    pub width: usize,
    pub height: usize,
    pub blocks: Blocks,
}

impl Plan {
    /// Only the full size.
    pub(super) fn full_size(settings: &MotionSearchSettings, width: usize, height: usize) -> Self {
        let mut plan = Self::new(settings, width, height);
        plan.levels.truncate(1);
        plan.growth = 1;
        plan
    }

    pub(super) fn new(settings: &MotionSearchSettings, width: usize, height: usize) -> Self {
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
        Self { levels, growth: 2 }
    }
}

/// One size of a picture, in 12 bits.
pub(crate) struct Level {
    pub width: usize,
    pub height: usize,
    samples: Vec<u16>,
}

impl Level {
    pub(super) fn all(frame: &Frame, plan: &Plan) -> Result<Vec<Self>> {
        Ok(Self::smaller(Self::first(frame)?, plan))
    }

    /// The first plane in its own size.
    pub(crate) fn first(frame: &Frame) -> Result<Self> {
        Self::of_plane(frame, 0)
    }

    fn of_plane(frame: &Frame, plane: usize) -> Result<Self> {
        match frame.shape().sample {
            SampleFormat::U8 => Self::read(frame, plane, |sample: u8| i32::from(sample) << 4),
            // Times a power of two, which no GPU rounds in another way.
            // These are from -0.5 to 0.5. What is no number becomes the least, as on the GPU.
            SampleFormat::F32 if plane > 0 => Self::read(frame, plane, |sample: f32| {
                let sample = if sample.is_nan() { -0.5 } else { sample };
                let steps = sample.clamp(-0.5, 0.5) * (MOST + 1) as f32;
                (steps.floor() as i32 + (MOST + 1) / 2).min(MOST)
            }),
            SampleFormat::F32 => Self::read(frame, plane, |sample: f32| {
                ((sample.clamp(0.0, 1.0) * (MOST + 1) as f32) as i32).min(MOST)
            }),
            format => {
                let bits = u16::BITS - format.max_value().unwrap_or(u16::MAX).leading_zeros();
                Self::read(frame, plane, |sample: u16| {
                    let sample = i32::from(sample);
                    let sample = if bits > 12 {
                        sample >> (bits - 12)
                    } else {
                        sample << (12 - bits)
                    };
                    sample.min(MOST)
                })
            }
        }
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

    fn read<T: Sample>(frame: &Frame, plane: usize, convert: impl Fn(T) -> i32) -> Result<Self> {
        let shape = frame.shape();
        let size = shape.plane_size(plane).expect("the plane exists");
        let mut samples = Vec::with_capacity(size.width * size.height);
        for row in frame.rows::<T>(plane)? {
            samples.extend(row.iter().map(|&sample| stored(convert(sample))));
        }
        Ok(Self {
            width: size.width,
            height: size.height,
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
    pub(crate) fn grey(width: usize, height: usize) -> Self {
        Self::made(width, height, |_, _| MOST / 2)
    }

    /// Beyond the edges the last sample repeats.
    #[inline]
    pub(crate) fn at(&self, x: isize, y: isize) -> i32 {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.samples[y * self.width + x].into()
    }

    /// The sample at a place in units, of which a sample has so many in each direction: 4 or 8.
    fn mixed(&self, [x, y]: [i32; 2], units: [i32; 2]) -> i32 {
        let [right, down] = [x & (units[0] - 1), y & (units[1] - 1)];
        let [x, y] = [x.div_euclid(units[0]), y.div_euclid(units[1])].map(|at| at as isize);
        let row = |y| self.at(x, y) * (units[0] - right) + self.at(x + 1, y) * right;
        let all = units[0] * units[1];
        (row(y) * (units[1] - down) + row(y + 1) * down + all / 2) / all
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

/// The planes with the colours, in 12 bits.
pub(super) struct Colours {
    planes: Vec<Level>,
    ratios: [usize; 2],
}

impl Colours {
    pub(super) fn new(frame: &Frame) -> Result<Self> {
        let layout = frame.shape().layout;
        let planes = 1..layout.plane_count();
        let planes: Result<_> = planes.map(|plane| Level::of_plane(frame, plane)).collect();
        Ok(Self {
            planes: planes?,
            ratios: blocks::ratios(layout, 1),
        })
    }

    /// The sum of the differences of a block, which is at `corner` here. `place` is where it is
    /// in the other picture, in quarters of a sample of the first plane.
    pub(super) fn difference(
        &self,
        other: &Self,
        size: usize,
        corner: [i32; 2],
        place: [i32; 2],
    ) -> i32 {
        let ratios = self.ratios.map(|ratio| ratio as i32);
        let units = ratios.map(|ratio| 4 * ratio);
        let mut sum = 0;
        for (own, other) in self.planes.iter().zip(&other.planes) {
            for down in 0..size as i32 / ratios[1] {
                for right in 0..size as i32 / ratios[0] {
                    let (x, y) = (corner[0] / ratios[0] + right, corner[1] / ratios[1] + down);
                    let place = [place[0] + units[0] * right, place[1] + units[1] * down];
                    sum += (own.at(x as isize, y as isize) - other.mixed(place, units)).abs();
                }
            }
        }
        sum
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
        let settings = MotionSearchSettings {
            block_size: 4,
            overlap: 0,
            ..MotionSearchSettings::default()
        };
        let plan = Plan::new(&settings, 16, 16);
        let first = Level::made(16, 16, |x, y| (x % 2 + 2 * (y % 2)) as i32);
        let levels = Level::smaller(first, &plan);
        // The mean of 0, 1, 2 and 3 is 1.5.
        assert_eq!((levels.len(), levels[1].at(3, 3)), (2, 2));
        assert_eq!(levels[1].at(-5, 99), 2);
    }
}

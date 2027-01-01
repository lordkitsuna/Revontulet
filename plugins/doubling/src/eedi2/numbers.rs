//! The numbers that all steps use.

use super::settings::Eedi2Settings;

/// By how much directions may differ, for each distance in samples that they go to the side.
/// For 31 samples and for no direction that is never enough.
const LIMITS: [i32; 33] = [
    6, 6, 7, 7, 8, 8, 9, 9, 9, 10, 10, 11, 11, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12, 12,
    12, 12, 12, 12, 12, -1, -1,
];

/// How many samples of an edge can be without directions to get some from its ends. The original
/// has no limit.
pub(crate) const LONGEST_GAP: usize = 64;

/// A direction is how many samples an edge goes to the right from one row to the row above. In
/// a map, one sample is `4 << shift`, and `straight` means straight up.
#[derive(Clone, Debug)]
pub(crate) struct Numbers {
    /// One step of 8-bit video is `1 << shift`.
    pub shift: u32,
    /// In a map: straight up.
    pub straight: i32,
    /// In a map: no direction.
    pub none: i32,
    /// [`LIMITS`] in the numbers of a map.
    pub limits: [i32; 33],
    /// How far to look for directions.
    pub reach: i32,
    /// How far to look where there turns out to be none.
    pub near: i32,
    /// [`Eedi2Settings::tolerance`] in steps of the format.
    pub noise: i32,
    /// The square of [`Eedi2Settings::steepness`].
    pub steepness: i32,
    pub line_contrast: i32,
    /// 81 times the variance.
    pub variance: i32,
    pub erode_below: i32,
    pub dilate_from: i32,
}

impl Numbers {
    /// `most` is the largest sample. `is_narrow` is for planes with half the columns.
    pub(crate) fn new(settings: &Eedi2Settings, most: u16, is_narrow: bool) -> Self {
        let shift = u16::BITS - most.leading_zeros() - 8;
        let half = u32::from(is_narrow);
        Self {
            shift,
            straight: 128 << shift,
            none: most.into(),
            limits: LIMITS.map(|limit| limit << shift),
            reach: settings.most_reach as i32 >> half,
            near: 4 >> half,
            noise: i32::from(settings.tolerance) << shift,
            steepness: i32::from(settings.steepness).pow(2),
            line_contrast: settings.line_contrast.into(),
            variance: i32::from(settings.variance) * 81,
            erode_below: settings.erode_below.into(),
            dilate_from: settings.dilate_from.into(),
        }
    }

    /// By how much others may differ from this direction of a map.
    pub(crate) fn limit(&self, direction: i32) -> i32 {
        let distance = (direction - self.straight).abs() >> (2 + self.shift);
        self.limits[distance as usize]
    }
}

/// Directions around a sample, without those that are none. At most nine.
pub(crate) struct Near {
    numbers: [i32; 9],
    count: usize,
}

/// Those of them that are close to the middle one.
pub(crate) struct Alike {
    pub sum: i32,
    pub count: usize,
}

impl Near {
    pub(crate) fn new(numbers: impl IntoIterator<Item = Option<i32>>) -> Self {
        let mut near = Self {
            numbers: [0; 9],
            count: 0,
        };
        for number in numbers.into_iter().flatten() {
            near.numbers[near.count] = number;
            near.count += 1;
        }
        near.numbers[..near.count].sort_unstable();
        near
    }

    pub(crate) fn count(&self) -> usize {
        self.count
    }

    /// The one in the middle, or the mean of two. There has to be one.
    pub(crate) fn middle(&self) -> i32 {
        let upper = self.numbers[self.count / 2];
        if self.count % 2 == 1 {
            upper
        } else {
            (self.numbers[self.count / 2 - 1] + upper + 1) / 2
        }
    }

    pub(crate) fn alike(&self, middle: i32, limit: i32) -> Alike {
        let all = self.numbers[..self.count].iter();
        let mut alike = Alike { sum: 0, count: 0 };
        for number in all.filter(|&number| (number - middle).abs() <= limit) {
            alike.sum += number;
            alike.count += 1;
        }
        alike
    }
}

impl Alike {
    /// The mean of these and the middle one, rounded.
    pub(crate) fn mean_with(&self, middle: i32) -> i32 {
        let count = self.count as i32 + 1;
        (2 * (self.sum + middle) + count) / (2 * count)
    }
}

//! What each direction costs at each sample.

use revontulet_api::SampleFormat;

use super::settings::Eedi3Settings;
use super::value::Value;
use crate::sangnom::Levels;

/// Weights are whole numbers of `2^13` to 1.
pub(super) const WEIGHT_BITS: u32 = 13;
/// The sums of windows lose so many bits before they are multiplied, as they get larger than
/// other numbers.
pub(super) const WINDOW_BITS: u32 = 3;
/// Costs are whole numbers of this many to a step of 8-bit video, as levels are.
const UNITS: f32 = 64.0;

/// The settings as whole numbers. With them the largest sum stays below `2^31`, and a cost below
/// `2^24`, which floats hold exactly.
pub(super) struct Costs {
    pub levels: Levels,
    pub distance: usize,
    pub radius: usize,
    /// For the three windows.
    pub window: i32,
    /// What each sample to the side costs.
    side: f32,
    /// For twice the difference to the samples above and below.
    pub made: i32,
    /// What a change of direction by one sample costs.
    pub change: i32,
}

impl Costs {
    pub(super) fn new(settings: &Eedi3Settings, sample: SampleFormat) -> Self {
        let rest = (1.0 - settings.connects - settings.steepens).max(0.0);
        let weight = (1 << WEIGHT_BITS) as f32;
        Self {
            levels: Levels::new(sample),
            distance: settings.most_reach,
            radius: settings.radius,
            window: (settings.connects / 3.0 * weight).round() as i32,
            side: settings.steepens * UNITS,
            made: (rest * 0.5 * weight).round() as i32,
            change: (settings.straightens * UNITS).round() as i32,
        }
    }

    /// What a direction costs that goes so far to the side.
    pub(super) fn aside(&self, side: isize) -> i32 {
        (self.side * side.unsigned_abs() as f32).round() as i32
    }

    fn window_cost(&self, sum: i32) -> i32 {
        (self.window * (sum >> WINDOW_BITS)) >> (WEIGHT_BITS - WINDOW_BITS)
    }

    /// How many directions there are: from `distance` to the left to as many to the right.
    pub(super) fn directions(&self) -> usize {
        2 * self.distance + 1
    }

    /// How many groups of four directions a picture on the GPU holds, one below the other. One is
    /// best, as pictures of 4K frames would get too large for some GPUs with two. But a shader
    /// can only read 14 pictures.
    pub(super) fn groups_held(&self) -> usize {
        if self.directions().div_ceil(4) <= 14 {
            1
        } else {
            2
        }
    }

    /// How many pictures hold all directions.
    pub(super) fn pictures(&self) -> usize {
        self.directions().div_ceil(4 * self.groups_held())
    }

    /// How many samples beyond a row's ends windows reach.
    pub(super) fn reach(&self) -> usize {
        2 * self.distance + self.radius
    }

    /// The costs for one missing row: those of all directions for its first sample, then for the
    /// next. `rows` are the four around it.
    pub(super) fn of_row<T: Value>(&self, rows: [&[T]; 4]) -> Vec<i32> {
        let (width, reach) = (rows[0].len(), self.reach());
        let (radius, distance) = (self.radius, self.distance);
        // Room for every place that is read.
        let beyond = reach + 2 * distance;
        let levels = rows.map(|row| {
            let places = 0..width + 2 * beyond;
            let samples = places.map(|x| row[x.saturating_sub(beyond).min(width - 1)]);
            let levels = samples.map(|sample| self.levels.level(sample));
            levels.collect::<Vec<i32>>()
        });
        let directions = self.directions();
        let mut costs = vec![0; width * directions];
        for number in 0..directions {
            let side = number.cast_signed() - distance.cast_signed();
            let differences: Vec<i32> = (0..width + 2 * reach)
                .map(|x| {
                    let right = x + 2 * distance;
                    let left = right.strict_add_signed(-2 * side);
                    let pairs = levels.windows(2);
                    pairs
                        .map(|rows| (rows[0][right] - rows[1][left]).abs())
                        .sum()
                })
                .collect();
            let windows: Vec<i32> = differences
                .windows(2 * radius + 1)
                .map(|window| window.iter().sum())
                .collect();
            let aside = self.aside(side);
            let [_, above, below, _] = &levels;
            for x in 0..width {
                let at = x + 2 * distance;
                let sum: i32 = [0, side, 2 * side]
                    .map(|side| windows[at.strict_add_signed(side)])
                    .iter()
                    .sum();
                let at = x + beyond;
                let made = above[at.strict_add_signed(side)] + below[at.strict_add_signed(-side)];
                let made = (2 * above[at] - made).abs() + (2 * below[at] - made).abs();
                costs[x * directions + number] =
                    self.window_cost(sum) + aside + ((self.made * made) >> WEIGHT_BITS);
            }
        }
        costs
    }
}

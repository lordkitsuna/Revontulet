//! Smoothing the differences of a plane, on the CPU.

/// How far the widest sum reaches to each side: the one that adds four rows.
const REACH: usize = 12;

/// Differences of two rows along a direction, for each gap between rows.
pub(crate) struct Smoothed {
    width: usize,
    numbers: Vec<i32>,
    /// What the numbers are made from, row by row.
    before: Vec<i32>,
    /// A row with [`REACH`] more on both sides.
    wide: Vec<i32>,
}

impl Smoothed {
    pub(crate) fn new(width: usize, gaps: usize) -> Self {
        Self {
            width,
            numbers: vec![0; width * gaps],
            before: Vec::new(),
            wide: Vec::with_capacity(width + 2 * REACH),
        }
    }

    pub(crate) fn numbers(&self) -> &[i32] {
        &self.numbers
    }

    /// For each gap.
    pub(crate) fn numbers_mut(&mut self) -> impl Iterator<Item = &mut [i32]> {
        self.numbers.chunks_exact_mut(self.width)
    }

    /// Smooths the differences, and rounds them down to a multiple of `2^shift`.
    pub(crate) fn smooth(&mut self, shift: i32) {
        // The next row counts as much as the row itself. Beyond the plane nothing differs.
        for at in 0..self.numbers.len().saturating_sub(self.width) {
            self.numbers[at] += self.numbers[at + self.width];
        }
        // Then all rows above, each with a share that is `7 / 16` of the one before. Each step
        // adds twice as many rows.
        for rows in [1, 2, 4] {
            self.before.clone_from(&self.numbers);
            let from = self.before.chunks_exact(self.width);
            let to = self.numbers.chunks_exact_mut(self.width).skip(rows);
            for (from, to) in from.zip(to) {
                let sums = summed(from, rows, &mut self.wide);
                for (to, sum) in to.iter_mut().zip(sums) {
                    *to += sum >> (4 * rows);
                }
            }
        }
        for row in self.numbers.chunks_exact_mut(self.width) {
            let sums = summed(row, 1, &mut self.wide);
            for (to, sum) in row.iter_mut().zip(sums) {
                *to = (sum - rounding(shift)).max(0) >> (4 + shift);
            }
        }
    }
}

/// What to take off a sum before it is rounded down to a multiple of `2^shift`, for the original
/// rounds each row before the next one uses it. A row loses half a step on average, `7 / 16` of
/// that reaches the next one, and so on: 7/18 in all. Sums are 16 times as large.
pub(crate) fn rounding(shift: i32) -> i32 {
    6 << shift
}

/// The sum of each sample and three on both sides, `times` times over. Beyond the edges the
/// last sample repeats.
fn summed<'wide>(row: &[i32], times: usize, wide: &'wide mut Vec<i32>) -> &'wide [i32] {
    let (first, last) = (row[0], row[row.len() - 1]);
    let reach = 3 * times;
    wide.clear();
    wide.resize(reach, first);
    wide.extend_from_slice(row);
    wide.resize(row.len() + 2 * reach, last);
    for time in (0..times).rev() {
        // Each sum is written where its first sample was, which no later one needs.
        for at in 0..row.len() + 6 * time {
            wide[at] = wide[at..at + 7].iter().sum();
        }
    }
    &wide[..row.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows of the original: each is smoothed together with the smoothed row before.
    fn one_after_the_other(differences: &[i32], width: usize) -> Vec<f64> {
        let rows: Vec<&[i32]> = differences.chunks(width).collect();
        let mut before = vec![0.0; width];
        let mut made = Vec::new();
        for (y, row) in rows.iter().enumerate() {
            let sums: Vec<f64> = (0..width)
                .map(|x| {
                    let next = rows.get(y + 1).map_or(0, |next| next[x]);
                    before[x] + f64::from(row[x] + next)
                })
                .collect();
            for (x, to) in before.iter_mut().enumerate() {
                let near = (0..7).map(|at| sums[(x + at).saturating_sub(3).min(width - 1)]);
                *to = near.sum::<f64>() / 16.0;
            }
            made.extend_from_slice(&before);
        }
        made
    }

    #[test]
    fn eight_rows_are_nearly_as_good_as_all() {
        let (width, gaps) = (40, 30);
        let mut smoothed = Smoothed::new(width, gaps);
        for (y, row) in smoothed.numbers_mut().enumerate() {
            for (x, to) in row.iter_mut().enumerate() {
                *to = ((x * 7 + y * 13) * (x + 3 * y + 5) % 16_320) as i32;
            }
        }
        let expected = one_after_the_other(smoothed.numbers(), width);
        smoothed.smooth(0);
        for (at, (&found, expected)) in smoothed.numbers().iter().zip(expected).enumerate() {
            // Near the sides repeating the last sample is not quite the same.
            if (12..width - 12).contains(&(at % width)) {
                let distance = (f64::from(found) - expected).abs();
                // Less than half a step of 8-bit video, which is 64 levels.
                assert!(distance < 30.0, "{found} is not {expected} at {at}");
            }
        }
    }
}

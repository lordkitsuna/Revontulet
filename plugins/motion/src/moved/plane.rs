//! Reading a plane between its samples and adding moved blocks to it, on the CPU.

use revontulet_api::Frame;
use revontulet_api::Result;

use super::samples::Number;
use super::window::Side;

/// The samples of a plane as floats.
pub(super) struct Plane {
    pub width: usize,
    pub height: usize,
    pub samples: Vec<f32>,
}

/// Where a block was in another frame, and how much that counts.
#[derive(Clone, Copy)]
pub(super) struct Moved {
    /// In quarters of a sample of the first plane.
    pub right: f32,
    pub down: f32,
    pub share: f32,
}

/// A place between samples, as the sample before it and how much each of four counts.
struct Taps {
    first: isize,
    /// Whether only the second one counts.
    is_whole: bool,
    weights: [f32; 4],
}

impl Taps {
    /// `vector` is in quarters of a sample of the first plane.
    fn new(start: usize, vector: f32, ratio: usize) -> Self {
        let place = vector / (4 * ratio) as f32;
        let whole = place.floor();
        Self {
            first: start as isize + whole as isize - 1,
            is_whole: place == whole,
            weights: cubic(place - whole),
        }
    }
}

/// A cubic curve through the samples (Catmull-Rom).
fn cubic(at: f32) -> [f32; 4] {
    [
        ((1.0 - 0.5 * at) * at - 0.5) * at,
        (1.5 * at - 2.5) * at * at + 1.0,
        ((2.0 - 1.5 * at) * at + 0.5) * at,
        (0.5 * at - 0.5) * at * at,
    ]
}

impl Plane {
    pub(super) fn new<T: Number>(frame: &Frame, plane: usize) -> Result<Self> {
        let mut samples = Vec::new();
        let (mut width, mut height) = (0, 0);
        for row in frame.rows::<T>(plane)? {
            samples.extend(row.iter().map(|sample| sample.to_float()));
            width = row.len();
            height += 1;
        }
        Ok(Self {
            width,
            height,
            samples,
        })
    }

    /// Beyond the edges the last sample repeats.
    fn row(&self, y: isize) -> &[f32] {
        let y = y.clamp(0, self.height as isize - 1) as usize;
        &self.samples[y * self.width..][..self.width]
    }

    /// The value at a place that is `way` from the sample at `at`, straight between samples.
    pub(super) fn between(&self, at: [usize; 2], way: [f32; 2]) -> f32 {
        let whole = way.map(f32::floor);
        let [right, down] = [way[0] - whole[0], way[1] - whole[1]];
        let first = at[0] as isize + whole[0] as isize;
        let last = self.width as isize - 1;
        let mix = |y: isize| {
            let row = self.row(at[1] as isize + whole[1] as isize + y);
            let sample = |x: isize| row[x.clamp(0, last) as usize];
            sample(first) + (sample(first + 1) - sample(first)) * right
        };
        mix(0) + (mix(1) - mix(0)) * down
    }

    /// Adds what the samples of `own` change by if they become those of `other`, for all
    /// blocks.
    pub(super) fn add(&mut self, own: &Self, other: &Self, sides: &[Side; 2], moved: &[Moved]) {
        let [across, down] = sides;
        let mut rows = vec![0.0; across.size * (down.size + 3)];
        for (number, moved) in moved.iter().enumerate() {
            if moved.share == 0.0 {
                continue;
            }
            let (column, row) = (number % across.count, number / across.count);
            let (left, top) = (column * across.step, row * down.step);
            let taps = Taps::new(left, moved.right, across.ratio);
            let taps_down = Taps::new(top, moved.down, down.ratio);
            for (from, to) in rows.chunks_exact_mut(across.size).enumerate() {
                let source = other.row(taps_down.first + from as isize);
                let last = source.len() as isize - 1;
                for (x, to) in to.iter_mut().enumerate() {
                    let first = taps.first + x as isize;
                    if taps.is_whole {
                        *to = source[(first + 1).clamp(0, last) as usize];
                        continue;
                    }
                    *to = (first..)
                        .zip(taps.weights)
                        .map(|(x, weight)| source[x.clamp(0, last) as usize] * weight)
                        .sum();
                }
            }
            for y in 0..down.size.min(self.height.saturating_sub(top)) {
                let share = moved.share * down.weight(row, y);
                let start = (top + y) * self.width + left;
                for x in 0..across.size.min(self.width.saturating_sub(left)) {
                    let tap = |tap: usize| rows[(y + tap) * across.size + x];
                    let sample = if taps_down.is_whole {
                        tap(1)
                    } else {
                        let weights = taps_down.weights.iter().enumerate();
                        weights.map(|(at, weight)| tap(at) * weight).sum()
                    };
                    let change = sample - own.samples[start + x];
                    self.samples[start + x] += share * across.weight(column, x) * change;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_is_that_of_catmull_and_rom() {
        assert_eq!(cubic(0.0), [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(cubic(0.5), [-0.0625, 0.5625, 0.5625, -0.0625]);
        assert_eq!(
            cubic(0.25),
            [-0.070_312_5, 0.867_187_5, 0.226_562_5, -0.023_437_5]
        );
    }
}

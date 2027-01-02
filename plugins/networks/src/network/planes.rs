//! `Planes`: a picture with many planes in the computer's memory, and what a layer makes of it.

use std::ops::Range;

use super::layer::Bend;
use super::layer::FOUR;
use super::layer::Kind;
use super::layer::Layer;

/// Some planes of the same size, one after the other. Their number is a multiple of four.
#[derive(Clone, Debug)]
pub(crate) struct Planes {
    pub size: [usize; 2],
    pub samples: Vec<f32>,
}

impl Planes {
    pub(crate) fn new(size: [usize; 2], fours: usize) -> Self {
        Self {
            size,
            samples: vec![0.0; size[0] * size[1] * fours * FOUR],
        }
    }

    pub(crate) fn row(&self, plane: usize, y: usize) -> &[f32] {
        let [width, height] = self.size;
        &self.samples[(plane * height + y) * width..][..width]
    }

    pub(crate) fn row_mut(&mut self, plane: usize, y: usize) -> &mut [f32] {
        let [width, height] = self.size;
        &mut self.samples[(plane * height + y) * width..][..width]
    }

    pub(crate) fn add(&mut self, other: &Self) {
        for (sample, other) in self.samples.iter_mut().zip(&other.samples) {
            *sample += other;
        }
    }

    /// Bends all samples. `numbers` are those of the network.
    pub(crate) fn bend(&mut self, bend: Bend, numbers: &[f32]) {
        let plane_size = self.size[0] * self.size[1];
        for (plane, samples) in self.samples.chunks_exact_mut(plane_size.max(1)).enumerate() {
            let slope = match bend {
                Bend::Straight => return,
                Bend::Slopes(start) => numbers[start * FOUR + plane],
                _ => 0.0,
            };
            for sample in samples {
                *sample = bend.of(*sample, slope);
            }
        }
    }
}

impl Bend {
    /// `slope` is that of the plane, for [`Bend::Slopes`].
    fn of(self, sample: f32, slope: f32) -> f32 {
        let leaking = |slope: f32| sample.max(0.0) + slope * sample.min(0.0);
        match self {
            Self::Straight => sample,
            Self::Limited => sample.max(0.0),
            Self::Smooth => sample / (1.0 + (-sample).exp()),
            Self::Leaking(slope) => leaking(slope),
            Self::Slopes(_) => leaking(slope),
            Self::Bulged => {
                // A well-known polynomial for `erf(|x| / sqrt(2))`, as the GPU has no such function.
                let t = 1.0 / (1.0 + 0.231_641_9 * sample.abs());
                let tail = t
                    * (0.127_414_8
                        + t * (-0.142_248_37
                            + t * (0.710_706_9 + t * (-0.726_576 + t * 0.530_702_7))));
                let tail = tail * (-0.5 * sample * sample).exp();
                sample.max(0.0) - sample.abs() * tail
            }
            Self::Share => 1.0 / (1.0 + (-sample).exp()),
            Self::Within(least, most) => sample.max(least).min(most),
        }
    }
}

impl Layer {
    /// What the layer makes. `picture` gives those that are there, by their numbers, and
    /// `numbers` are those of the network.
    pub(crate) fn run<'pictures>(
        &self,
        numbers: &[f32],
        picture: impl Fn(usize) -> &'pictures Planes,
    ) -> Planes {
        let source = picture(self.source);
        let sum = self.added_before.map(|other| {
            let mut sum = source.clone();
            sum.add(picture(other));
            sum
        });
        let source = sum.as_ref().unwrap_or(source);
        let size = self.size(source.size).expect("the size was checked before");
        let mut made = Planes::new(size, self.fours_out);
        for to in 0..self.fours_out * FOUR {
            let bias = self.biases.map_or(0.0, |start| numbers[start * FOUR + to]);
            for y in 0..size[1] {
                let row = made.row_mut(to, y);
                row.fill(bias);
                for from in 0..self.fours_in * FOUR {
                    self.add_plane(numbers, source, [from, to], y, row);
                }
            }
        }
        if let Some(other) = self.added_after {
            made.add(picture(other));
        }
        made.bend(self.bend, numbers);
        made
    }

    /// Adds what plane `from` gives to a row of plane `to`.
    fn add_plane(
        &self,
        numbers: &[f32],
        source: &Planes,
        [from, to]: [usize; 2],
        y: usize,
        row: &mut [f32],
    ) {
        let window = self.kind.window();
        let [across, down] = window.sides;
        let weight = |tap: usize| {
            let before = (to / FOUR * window.taps() + tap) * self.fours_in * FOUR + from;
            numbers[(self.weights + before) * FOUR + to % FOUR]
        };
        for tap_down in 0..down {
            let y = match self.kind {
                Kind::Gather(_) => (y * window.stride[1] + tap_down).checked_sub(window.before[1]),
                Kind::Spread(_) => (y + window.before[1])
                    .checked_sub(tap_down)
                    .filter(|moved| moved.is_multiple_of(window.stride[1]))
                    .map(|moved| moved / window.stride[1]),
            };
            // Beyond the edges are zeros.
            let Some(y) = y.filter(|&y| y < source.size[1]) else {
                continue;
            };
            let samples = source.row(from, y);
            for tap in 0..across {
                let weight = weight(tap_down * across + tap);
                let (stride, before) = (window.stride[0], window.before[0]);
                match self.kind {
                    Kind::Gather(_) => {
                        // The first place at which this tap is inside of the picture.
                        let first = before.saturating_sub(tap).div_ceil(stride);
                        let start = first * stride + tap - before;
                        let taken = samples.get(start..).unwrap_or_default();
                        let sums = row.get_mut(first..).unwrap_or_default();
                        add_scaled(sums.iter_mut(), taken.iter().step_by(stride), weight);
                    }
                    Kind::Spread(_) => {
                        // The first sample from which this tap ends up in the row.
                        let first = before.saturating_sub(tap).div_ceil(stride);
                        let start = first * stride + tap - before;
                        let taken = samples.get(first..).unwrap_or_default();
                        let sums = row.get_mut(start..).unwrap_or_default();
                        add_scaled(sums.iter_mut().step_by(stride), taken.iter(), weight);
                    }
                }
            }
        }
    }
}

fn add_scaled<'samples>(
    sums: impl Iterator<Item = &'samples mut f32>,
    samples: impl Iterator<Item = &'samples f32>,
    weight: f32,
) {
    for (sum, sample) in sums.zip(samples) {
        *sum += weight * sample;
    }
}

/// A row of a tile, with `offset` added. Beyond the frame its last samples repeat.
pub(crate) fn cut_row(row: &[f32], across: Range<usize>, offset: f32) -> impl Iterator<Item = f32> {
    across.map(move |x| held(row[x.min(row.len() - 1)] + offset))
}

/// Holds a sample between black and white. What is no number becomes black.
pub(crate) fn held(sample: f32) -> f32 {
    if sample > 0.0 { sample.min(1.0) } else { 0.0 }
}

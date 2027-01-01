//! The large network that guesses a sample.

use std::sync::Arc;

use super::settings::Nnedi3Window;
use super::wide;
use super::wide::Wide;

/// How many numbers a pair of neurons has besides its weights.
const BIASES: usize = 4;

/// How many products are added up side by side.
const LANES: usize = 8;

pub(crate) struct Predictor {
    /// Columns and rows of the window.
    size: (usize, usize),
    /// For each pair of neurons the weights of the one that says how much a guess counts, those
    /// of the one that guesses, and what to add to the sum of each. Two zeros make it a
    /// multiple of four.
    pairs: Arc<[f32]>,
}

/// What a window has besides its shape.
struct Contrast {
    mean: f32,
    /// The standard deviation.
    spread: f32,
}

impl Predictor {
    /// `weights` are those of all neurons that weigh, then of all that guess, and then what to
    /// add for each.
    pub(crate) fn new(weights: &[f32], window: Nnedi3Window, count: usize) -> Self {
        let size = window.size();
        let length = size.0 * size.1;
        let (weights, biases) = weights.split_at(2 * count * length);
        // What all weights of a neuron have in common has no effect on a window with a mean of
        // 0. What all neurons that weigh have in common has none on their shares.
        let level = |weights: &[f32]| {
            let mean = weights.iter().copied().map(f64::from).sum::<f64>() / length as f64;
            weights
                .iter()
                .map(|&weight| f64::from(weight) - mean)
                .collect::<Vec<f64>>()
        };
        let neurons: Vec<Vec<f64>> = weights.chunks_exact(length).map(level).collect();
        let (weighing, guessing) = neurons.split_at(count);
        let shared: Vec<f64> = (0..length)
            .map(|sample| {
                let all = weighing.iter().map(|weights| weights[sample]);
                all.sum::<f64>() / count as f64
            })
            .collect();
        let shared_bias =
            biases[..count].iter().copied().map(f64::from).sum::<f64>() / count as f64;
        let mut pairs = Vec::with_capacity(count * (2 * length + BIASES));
        for (number, (weighing, guessing)) in weighing.iter().zip(guessing).enumerate() {
            let own = weighing.iter().zip(&shared);
            pairs.extend(own.map(|(weight, shared)| (weight - shared) as f32));
            pairs.extend(guessing.iter().map(|&weight| weight as f32));
            pairs.push((f64::from(biases[number]) - shared_bias) as f32);
            pairs.push(biases[count + number]);
            pairs.extend([0.0; BIASES - 2]);
        }
        Self {
            size,
            pairs: pairs.into(),
        }
    }

    /// Columns and rows of the window.
    pub(crate) fn size(&self) -> (usize, usize) {
        self.size
    }

    /// How often the shader reads for a sample: the window, and four weights at a time.
    pub(crate) fn reads(&self) -> usize {
        self.size.0 * self.size.1 + self.pairs.len() / 4
    }

    /// How many pairs of neurons there are.
    pub(crate) fn count(&self) -> usize {
        self.pairs.len() / self.pair_length()
    }

    /// How many numbers there are for each pair of neurons, a multiple of four.
    pub(crate) fn pair_length(&self) -> usize {
        2 * self.size.0 * self.size.1 + BIASES
    }

    /// All weights, for the shader.
    pub(crate) fn table(&self) -> &Arc<[f32]> {
        &self.pairs
    }

    /// Guesses sample `x` of the missing row below the row `above`. `window` is for memory that
    /// can be used again.
    pub(crate) fn guess(&self, wide: &Wide, above: isize, x: usize, window: &mut Vec<f32>) -> f32 {
        let (columns, rows) = self.size;
        let start = wide::REACH + x + 1 - columns / 2;
        let first = above + 1 - rows as isize / 2;
        window.clear();
        for row in 0..rows as isize {
            window.extend_from_slice(&wide.row(first + row)[start..start + columns]);
        }
        let Contrast { mean, spread } = levelled(window);
        if spread == 0.0 {
            return mean;
        }
        let length = window.len();
        let (mut guess, mut shares) = (0.0, 0.0);
        for pair in self.pairs.chunks_exact(2 * length + BIASES) {
            let (weighing, rest) = pair.split_at(length);
            let (guessing, biases) = rest.split_at(length);
            let share = (product(window, weighing) + biases[0])
                .clamp(-80.0, 80.0)
                .exp();
            let sum = product(window, guessing) + biases[1];
            guess += share * (sum / (1.0 + sum.abs()));
            shares += share;
        }
        if shares > 1e-10 {
            mean + 5.0 * guess / shares * spread
        } else {
            mean
        }
    }
}

/// Gives a window a mean of 0 and a standard deviation of 1. If all of its samples are the same,
/// or nearly so, the spread is 0.
fn levelled(window: &mut [f32]) -> Contrast {
    let length = window.len() as f32;
    // Without this large samples would leave few digits for their differences.
    let first = window[0];
    for sample in window.iter_mut() {
        *sample -= first;
    }
    let mean = window.iter().sum::<f32>() / length;
    for sample in window.iter_mut() {
        *sample -= mean;
    }
    let variance = product(window, window) / length;
    let mut spread = 0.0;
    if variance > f32::EPSILON {
        spread = variance.sqrt();
        for sample in window.iter_mut() {
            *sample /= spread;
        }
    }
    Contrast {
        mean: first + mean,
        spread,
    }
}

/// The sum of the products. Windows have a multiple of [`LANES`] samples.
fn product(one: &[f32], other: &[f32]) -> f32 {
    let mut sums = [0.0; LANES];
    let (one, _) = one.as_chunks::<LANES>();
    let (other, _) = other.as_chunks::<LANES>();
    for (one, other) in one.iter().zip(other) {
        for ((sum, one), other) in sums.iter_mut().zip(one).zip(other) {
            *sum += one * other;
        }
    }
    sums.iter().sum()
}

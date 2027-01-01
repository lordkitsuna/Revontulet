//! The small networks that decide where a cubic guess is good enough.

use std::sync::Arc;

use super::settings::Nnedi3Prescreen;
use super::weights;
use super::wide;
use super::wide::Wide;

/// The numbers of four neurons.
type Four = [f32; 4];

/// Rows of the window: two above the missing sample, and two below.
const ROWS: usize = 4;

/// The networks have four neurons in each layer. Weights are sorted by what they apply to, so
/// each entry has that weight of all four.
pub(crate) struct Prescreener {
    kind: Kind,
    /// Weights for the samples of the window, row by row.
    samples: Vec<Four>,
    samples_bias: Four,
    /// Weights for the results of the first layer.
    second: [Four; 4],
    second_bias: Four,
    /// The older network has a third layer, with weights for the results of both.
    third: Option<([Four; 8], Four)>,
    /// All of them in this order.
    table: Arc<[f32]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// It decides about one sample.
    Older,
    /// It decides about four at once.
    Newer,
}

impl Kind {
    /// Columns of the window.
    pub(crate) fn columns(self) -> usize {
        match self {
            Self::Older => 12,
            Self::Newer => 16,
        }
    }

    /// Those left of the first sample to decide about.
    pub(crate) fn left(self) -> usize {
        match self {
            Self::Older => 5,
            Self::Newer => 6,
        }
    }
}

/// How a neuron's sum becomes its result.
fn softened(sum: f32) -> f32 {
    sum / (1.0 + sum.abs())
}

/// The sums of four neurons.
fn sums<'numbers>(
    numbers: impl IntoIterator<Item = &'numbers f32>,
    weights: &[Four],
    bias: Four,
) -> Four {
    let mut sums = bias;
    for (number, weights) in numbers.into_iter().zip(weights) {
        for (sum, weight) in sums.iter_mut().zip(weights) {
            *sum += number * weight;
        }
    }
    sums
}

impl Prescreener {
    /// `most` is the largest sample of whole numbers.
    pub(crate) fn new(prescreen: Nnedi3Prescreen, most: Option<u16>) -> Option<Self> {
        let numbers = weights::prescreener(prescreen)?;
        let kind = if prescreen == Nnedi3Prescreen::Older {
            Kind::Older
        } else {
            Kind::Newer
        };
        let length = kind.columns() * ROWS;
        // The weight of neuron `neuron` for a sample.
        let place = |sample: usize, neuron: usize| match kind {
            Kind::Older => neuron * length + sample,
            Kind::Newer => (sample / 8) * 32 + neuron * 8 + sample % 8,
        };
        let scale = most.map_or(0.5, |most| f64::from(most) / 2.0);
        let means: [f64; 4] = std::array::from_fn(|neuron| {
            let all = (0..length).map(|sample| f64::from(numbers[place(sample, neuron)]));
            all.sum::<f64>() / length as f64
        });
        let weight = |sample, neuron| {
            let weight = f64::from(numbers[place(sample, neuron)]);
            ((weight - means[neuron]) / scale) as f32
        };
        let samples = (0..length)
            .map(|sample| std::array::from_fn(|neuron| weight(sample, neuron)))
            .collect();
        let rest = &numbers[4 * length..];
        let four = |start: usize| std::array::from_fn(|neuron| rest[start + neuron]);
        let (second, third) = match kind {
            Kind::Older => {
                let second = |from, neuron| rest[4 + 4 * neuron + from];
                let third = |from, neuron| rest[24 + 8 * neuron + from];
                (
                    std::array::from_fn(|from| std::array::from_fn(|neuron| second(from, neuron))),
                    Some((
                        std::array::from_fn(|from| {
                            std::array::from_fn(|neuron| third(from, neuron))
                        }),
                        four(56),
                    )),
                )
            }
            Kind::Newer => (std::array::from_fn(|from| four(4 + 4 * from)), None),
        };
        let mut prescreener = Self {
            kind,
            samples,
            samples_bias: four(0),
            second,
            second_bias: four(20),
            third,
            table: Arc::default(),
        };
        prescreener.table = prescreener.listed();
        Some(prescreener)
    }

    fn listed(&self) -> Arc<[f32]> {
        let mut table = self.samples.as_flattened().to_vec();
        table.extend(self.samples_bias);
        table.extend(self.second.as_flattened());
        table.extend(self.second_bias);
        if let Some((third, bias)) = &self.third {
            table.extend(third.as_flattened());
            table.extend(bias);
        }
        table.into()
    }

    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }

    /// All weights, for the shader.
    pub(crate) fn table(&self) -> &Arc<[f32]> {
        &self.table
    }

    /// Sets for each sample of a missing row whether it needs the predictor. `above` is the
    /// row above it.
    pub(crate) fn screen(&self, wide: &Wide, above: isize, needs_network: &mut [bool]) {
        let rows = [-1, 0, 1, 2].map(|row| wide.row(above + row));
        let columns = self.kind.columns();
        let step = match self.kind {
            Kind::Older => 1,
            Kind::Newer => 4,
        };
        for (number, needs_network) in needs_network.chunks_mut(step).enumerate() {
            let start = wide::REACH + number * step - self.kind.left();
            let window = rows.iter().flat_map(|row| &row[start..start + columns]);
            let first = sums(window, &self.samples, self.samples_bias);
            let decided = self.decided(first);
            needs_network.copy_from_slice(&decided[..needs_network.len()]);
        }
    }

    /// The layers after the first. The older network only decides about the first sample.
    fn decided(&self, first: Four) -> [bool; 4] {
        let mut results = first.map(softened);
        let Some((third, third_bias)) = &self.third else {
            let second = sums(&results, &self.second, self.second_bias);
            return second.map(|sum| sum <= 0.0);
        };
        // One sum is used as it is.
        results[0] = first[0];
        let second = sums(&results, &self.second, self.second_bias).map(softened);
        let third = sums(results.iter().chain(&second), third, *third_bias);
        [third[2].max(third[3]) > third[0].max(third[1]); 4]
    }
}

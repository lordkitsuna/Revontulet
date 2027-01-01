//! Window functions: how much each sample of a block counts.

use std::f64::consts::PI;

/// The shape of a window. All but `Rectangular` count the middle of a block most, which
/// keeps its edges from looking like high frequencies.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum DfttestWindow {
    /// One period of a cosine.
    Hann,
    /// The same, but not down to 0 at the edges.
    Hamming,
    /// Narrower, with two cosines.
    Blackman,
    /// Narrower still, with three cosines.
    BlackmanHarris,
    /// With six cosines.
    BlackmanHarris7,
    /// A Bessel function. A larger `beta` makes it narrower. The original has 2.5.
    #[non_exhaustive]
    Kaiser {
        /// From 0 to 20.
        beta: f64,
    },
    /// Measures how strong frequencies are most exactly.
    FlatTop,
    /// All samples count the same.
    Rectangular,
    /// A triangle.
    Bartlett,
    /// Between a triangle and a cosine.
    BartlettHann,
    /// Much like `BlackmanHarris`.
    Nuttall,
    /// Between `BlackmanHarris` and `Nuttall`.
    BlackmanNuttall,
}

impl DfttestWindow {
    /// [`DfttestWindow::Kaiser`] with this `beta`.
    #[must_use]
    pub const fn kaiser(beta: f64) -> Self {
        Self::Kaiser { beta }
    }

    /// The weights of `size` samples.
    pub(crate) fn weights(self, size: usize) -> Vec<f64> {
        (0..size)
            .map(|n| self.weight((n as f64 + 0.5) / size as f64))
            .collect()
    }

    /// The weight at a place from 0 to 1.
    fn weight(self, place: f64) -> f64 {
        // The first factor, and those of cosines with 1, 2 and more periods.
        let cosines = |factors: &[f64]| -> f64 {
            let terms = factors.iter().enumerate();
            terms
                .map(|(periods, factor)| factor * (2.0 * PI * periods as f64 * place).cos())
                .sum()
        };
        match self {
            Self::Hann => cosines(&[0.5, -0.5]),
            Self::Hamming => cosines(&[0.53836, -0.46164]),
            Self::Blackman => cosines(&[0.42, -0.5, 0.08]),
            Self::BlackmanHarris => cosines(&[0.35875, -0.48829, 0.14128, -0.01168]),
            Self::BlackmanHarris7 => cosines(&[
                0.271_051_400_693_424_15,
                -0.433_297_939_234_486_06,
                0.218_122_999_543_110_62,
                -0.065_925_446_388_030_9,
                0.010_811_742_098_372_268,
                -7.765_848_252_250_934e-4,
                1.388_721_735_090_319_8e-5,
            ]),
            Self::Kaiser { beta } => {
                let side = 2.0 * place - 1.0;
                bessel(PI * beta * (1.0 - side * side).sqrt()) / bessel(PI * beta)
            }
            Self::FlatTop => cosines(&[0.281_063_9, -0.520_897_2, 0.198_039_9]),
            Self::Rectangular => 1.0,
            Self::Bartlett => 1.0 - (2.0 * place - 1.0).abs(),
            // The original leaves out the absolute value of the middle term.
            Self::BartlettHann => 0.62 - 0.48 * (place - 0.5) - 0.38 * (2.0 * PI * place).cos(),
            Self::Nuttall => cosines(&[0.355_768, -0.487_396, 0.144_232, -0.012_604]),
            Self::BlackmanNuttall => {
                cosines(&[0.363_581_9, -0.489_177_5, 0.136_599_5, -0.010_641_1])
            }
        }
    }
}

/// The modified Bessel function of order 0.
fn bessel(at: f64) -> f64 {
    let half = at / 2.0;
    let (mut term, mut sum) = (1.0, 1.0);
    // The original stops there, too.
    for k in 1..15 {
        term *= half / f64::from(k);
        sum += term * term;
        if term <= 1e-8 {
            break;
        }
    }
    sum
}

/// Scales a window for blocks that start every `step` samples and overlap, so that the
/// squares of all weights at a place add up to 1: it is applied twice.
pub(crate) fn normalised(weights: &[f64], step: usize) -> Vec<f64> {
    let sum = |at: usize| -> f64 {
        let all = weights.iter().skip(at % step).step_by(step);
        all.map(|weight| weight * weight).sum()
    };
    let scaled = weights.iter().enumerate();
    scaled.map(|(at, weight)| weight / sum(at).sqrt()).collect()
}

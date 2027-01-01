//! Everything that stays the same for all blocks.

use std::sync::Arc;

use crate::complex::Factor;
use crate::settings::DfttestRule;
use crate::settings::DfttestSettings;
use crate::settings::DfttestSigma;
use crate::settings::DfttestSigmaPoint;
use crate::window;

pub(crate) struct Plan {
    /// Rows and columns of a block.
    pub size: usize,
    pub overlap: usize,
    /// All frames of a block.
    pub frames: usize,
    /// The weight of each column, and of each row. Samples get it before and after.
    pub weights: Vec<f32>,
    /// The weight of each frame. It undoes that the transforms multiply all numbers.
    pub time_weights: Vec<f32>,
    /// What a flat block looks like, for the frequency 0 as 1: the product of a factor for
    /// the horizontal, the vertical and the temporal frequency. `None` if means are not
    /// kept.
    pub flat: Option<Flat>,
    /// `sigma` for each frequency: see [`Plan::sigma_at`].
    pub sigmas: Arc<[f32]>,
    pub rule: ScaledRule,
}

pub(crate) struct Flat {
    pub space: Vec<Factor>,
    pub time: Vec<Factor>,
}

/// A [`DfttestRule`] whose powers are those of the transformed numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScaledRule {
    Wiener { power: f32 },
    Threshold,
    Multiply,
    MultiplyRange { least: f32, most: f32, outside: f32 },
    Enhance { least: f32, most: f32 },
}

impl ScaledRule {
    /// The factor for a frequency of this power.
    #[inline]
    pub(crate) fn factor(self, power: f32, sigma: f32) -> f32 {
        const TINY: f32 = 1e-15;
        match self {
            Self::Wiener { power: exponent } => {
                let factor = ((power - sigma) / (power + TINY)).max(0.0);
                if exponent == 1.0 {
                    factor
                } else {
                    factor.powf(exponent)
                }
            }
            Self::Threshold => f32::from(u8::from(power >= sigma)),
            Self::Multiply => sigma,
            Self::MultiplyRange {
                least,
                most,
                outside,
            } => {
                if power >= least && power <= most {
                    sigma
                } else {
                    outside
                }
            }
            Self::Enhance { least, most } => {
                sigma * (power * most / ((power + least) * (power + most) + TINY)).sqrt()
            }
        }
    }
}

impl Plan {
    pub(crate) fn new(settings: &DfttestSettings) -> Self {
        let size = settings.block_size;
        let frames = 2 * settings.frames + 1;
        let step = size - settings.overlap;
        let weights = window::normalised(&settings.window.weights(size), step);
        let volume = (size * size * frames) as f64;
        let time_weights = settings.time_window.weights(frames);
        let time_weights: Vec<f64> = time_weights
            .iter()
            .map(|weight| weight / volume.sqrt())
            .collect();
        let squares = |weights: &[f64]| weights.iter().map(|weight| weight * weight).sum::<f64>();
        // Noise of power 1 has this power in each frequency.
        let scale = squares(&time_weights) * squares(&weights).powi(2);
        let scaled = |power: f32| (f64::from(power) * scale) as f32;
        let rule = match settings.rule {
            DfttestRule::Wiener { power } => ScaledRule::Wiener { power },
            DfttestRule::Threshold => ScaledRule::Threshold,
            DfttestRule::Multiply => ScaledRule::Multiply,
            DfttestRule::MultiplyRange {
                least,
                most,
                outside,
            } => ScaledRule::MultiplyRange {
                least: scaled(least),
                most: scaled(most),
                outside,
            },
            DfttestRule::Enhance { least, most } => ScaledRule::Enhance {
                least: scaled(least),
                most: scaled(most),
            },
        };
        let is_power = matches!(
            settings.rule,
            DfttestRule::Wiener { .. } | DfttestRule::Threshold
        );
        let sigma_scale = if is_power { scale } else { 1.0 };
        let sigmas = sigmas(&settings.sigma, size, frames);
        Self {
            size,
            overlap: settings.overlap,
            frames,
            flat: settings.keeps_mean.then(|| Flat {
                space: flat(&weights),
                time: flat(&time_weights),
            }),
            weights: weights.iter().map(|&weight| weight as f32).collect(),
            time_weights: time_weights.iter().map(|&weight| weight as f32).collect(),
            sigmas: sigmas
                .iter()
                .map(|sigma| (sigma * sigma_scale) as f32)
                .collect(),
            rule,
        }
    }

    /// Where `sigmas` has the frequency of row `y` and column `x` in frame `t` of a
    /// transformed block. The upper half of each is the lower one mirrored.
    pub(crate) fn sigma_at(&self, t: usize, y: usize, x: usize) -> usize {
        let half = self.size / 2 + 1;
        let (y, x) = (y.min(self.size - y), x.min(self.size - x));
        (t.min(self.frames - t) * half + y) * half + x
    }
}

/// The transform of a window, divided by its first number.
fn flat(weights: &[f64]) -> Vec<Factor> {
    let sum: f64 = weights.iter().sum();
    let size = weights.len();
    let at = |frequency: usize| {
        let (mut real, mut imaginary) = (0.0, 0.0);
        for (place, weight) in weights.iter().enumerate() {
            let share = (frequency * place % size) as f64 / size as f64;
            let (sine, cosine) = (-share * std::f64::consts::TAU).sin_cos();
            real += weight * cosine;
            imaginary += weight * sine;
        }
        Factor {
            real: (real / sum) as f32,
            imaginary: (imaginary / sum) as f32,
        }
    };
    (0..size).map(at).collect()
}

/// `sigma` for each frequency of the lower halves.
fn sigmas(sigma: &DfttestSigma, size: usize, frames: usize) -> Vec<f64> {
    // How high a frequency is, from 0 to 1.
    // With the precision of the points, so that a frequency can be exactly at one.
    let height = |at: usize, size: usize| {
        if size == 1 {
            0.0
        } else {
            at as f32 / (size / 2) as f32
        }
    };
    let axes: f32 = if frames == 1 { 2.0 } else { 3.0 };
    let mut all = Vec::with_capacity((frames / 2 + 1) * (size / 2 + 1).pow(2));
    for t in 0..=frames / 2 {
        for y in 0..=size / 2 {
            for x in 0..=size / 2 {
                let (t, y, x) = (height(t, frames), height(y, size), height(x, size));
                all.push(match sigma {
                    DfttestSigma::Same(sigma) => f64::from(*sigma),
                    DfttestSigma::Radial(points) => {
                        between(points, ((t * t + y * y + x * x) / axes).sqrt(), 1.0)
                    }
                    DfttestSigma::ByAxis {
                        horizontal,
                        vertical,
                        temporal,
                    } => {
                        let share = 1.0 / f64::from(axes);
                        let time = if frames == 1 {
                            1.0
                        } else {
                            between(temporal, t, share)
                        };
                        time * between(vertical, y, share) * between(horizontal, x, share)
                    }
                });
            }
        }
    }
    all
}

/// The strength at a frequency, evenly between that of the points around it. They are taken
/// to this power first.
fn between(points: &[DfttestSigmaPoint], frequency: f32, power: f64) -> f64 {
    let place = |point: &DfttestSigmaPoint| point.frequency;
    let value = |point: &DfttestSigmaPoint| f64::from(point.sigma).powf(power);
    let below = points.iter().filter(|point| place(point) <= frequency);
    let above = points.iter().filter(|point| place(point) >= frequency);
    // Rounding can take a frequency just above 1, where there is no point.
    let below = below.max_by(|one, other| place(one).total_cmp(&place(other)));
    let above = above.min_by(|one, other| place(one).total_cmp(&place(other)));
    match (below, above) {
        (Some(below), Some(above)) => {
            let distance = place(above) - place(below);
            if distance <= 0.0 {
                return value(below);
            }
            let share = f64::from((frequency - place(below)) / distance);
            value(below) * (1.0 - share) + value(above) * share
        }
        (Some(point), None) | (None, Some(point)) => value(point),
        (None, None) => 0.0,
    }
}

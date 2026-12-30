//! The map of differences on the CPU.

use crate::picture::Picture;

use super::bands::Bands;
use super::lines::Lines;
use super::numbers::Blurs;
use super::numbers::HIDING_LOW;
use super::numbers::HIDING_REST;
use super::numbers::HIDING_ROOT;
use super::numbers::HIDING_WEIGHT;
use super::numbers::HIDING_WEIGHTS;
use super::numbers::HIGH_WEIGHTS;
use super::numbers::LOW_WEIGHTS;
use super::numbers::LineWeights;
use super::numbers::MIDDLE_WEIGHTS;
use super::numbers::MIXED;
use super::numbers::OVERALL;
use super::numbers::SMALLEST_WEIGHTS;

/// How far to look for places with less detail.
const STEP: usize = 3;

/// The map of differences of pictures of one size, in linear light.
fn map(original: &Picture, own: &Picture, brightness: f32, blurs: &Blurs) -> Vec<f32> {
    let width = own.width;
    let bands = [original, own].map(|picture| Bands::new(picture, brightness, blurs));
    let [original, own] = &bands;
    let mut rest = vec![0.0; width * original.low.height];
    let [high_x, high_y, middle_x, middle_y] = LineWeights::coarse();
    let [finest_x, finest_y] = LineWeights::fine();
    for (lines, weights, original, own) in [
        (Lines::Coarse, high_x, &original.high[0], &own.high[0]),
        (Lines::Coarse, high_y, &original.high[1], &own.high[1]),
        (
            Lines::Coarse,
            middle_x,
            &original.middle.planes[0],
            &own.middle.planes[0],
        ),
        (
            Lines::Coarse,
            middle_y,
            &original.middle.planes[1],
            &own.middle.planes[1],
        ),
        (Lines::Fine, finest_x, &original.finest[0], &own.finest[0]),
        (Lines::Fine, finest_y, &original.finest[1], &own.finest[1]),
    ] {
        let pairs = original.iter().zip(own);
        let weighted: Vec<f32> = pairs
            .map(|(&original, &own)| weights.weighted(original, own))
            .collect();
        lines.add_squares(&weighted, width, &mut rest);
    }
    let [hiding, own_hiding] = bands.each_ref().map(|bands| hiding(bands, blurs));
    let least = least_nearby(&hiding, width);
    let differences = rest.iter().enumerate().map(|(at, lines)| {
        let mut rest = *lines;
        for (plane, weight) in HIGH_WEIGHTS.iter().enumerate() {
            rest += weight * detail_error(original.high[plane][at], own.high[plane][at]);
        }
        let mut low = 0.0;
        for plane in 0..3 {
            let square = |original: &Picture, own: &Picture| {
                let difference = original.planes[plane][at] - own.planes[plane][at];
                difference * difference
            };
            rest += MIDDLE_WEIGHTS[plane] * square(&original.middle, &own.middle);
            low += LOW_WEIGHTS[plane] * square(&original.low, &own.low);
        }
        let difference = hiding[at] - own_hiding[at];
        rest += HIDING_WEIGHT * difference * difference;
        (low * visible(least[at], HIDING_LOW) + rest * visible(least[at], HIDING_REST)).sqrt()
    });
    differences.collect()
}

/// The whole map. `halves` are the pictures at half the size, if they are large enough.
pub(super) fn mixed_map(
    pictures: [&Picture; 2],
    halves: Option<[&Picture; 2]>,
    brightness: f32,
) -> Vec<f32> {
    let blurs = Blurs::new();
    let [original, own] = pictures;
    let mut mixed = map(original, own, brightness, &blurs);
    if let Some([original, own]) = halves {
        let half = map(original, own, brightness, &blurs);
        for (y, row) in mixed.chunks_exact_mut(pictures[0].width).enumerate() {
            let from = &half[y / 2 * own.width..][..own.width];
            for (x, sample) in row.iter_mut().enumerate() {
                *sample = *sample * MIXED[0] + from[x / 2] * MIXED[1];
            }
        }
    }
    mixed
}

impl LineWeights {
    /// The difference of two samples, with more for what is lost or too much.
    fn weighted(&self, original: f32, own: f32) -> f32 {
        let size = original.abs();
        // As if the original were positive.
        let sign = if original < 0.0 { -1.0 } else { 1.0 };
        let own = own * sign;
        let excess = (0.55 * size - own).max(0.0) - (own - 1.05 * size).max(0.0);
        let scale = 1.0 / (self.large + 0.5 * (size + own.abs()));
        sign * scale * (self.difference * (size - own) + self.excess * excess)
    }
}

/// The squared error of a sample of detail.
fn detail_error(original: f32, own: f32) -> f32 {
    let size = original.abs();
    let own = if original < 0.0 { -own } else { own };
    let excess = (0.4 * size - own).max(0.0) + (own - size).max(0.0);
    0.8 * ((size - own) * (size - own) + excess * excess)
}

/// How much detail there is that can hide errors.
fn hiding(bands: &Bands, blurs: &Blurs) -> Vec<f32> {
    let [factor, bias] = HIDING_ROOT;
    let bias = factor * bias;
    let amounts: Vec<f32> = (0..bands.high[0].len())
        .map(|at| {
            let [x, y] = [0, 1].map(|plane| {
                (bands.high[plane][at] + bands.finest[plane][at]) * HIDING_WEIGHTS[plane]
            });
            (factor * (x * x + y * y).sqrt() + bias).sqrt() - bias.sqrt()
        })
        .collect();
    blurs.hiding.apply(&amounts, bands.low.width)
}

/// A mean of the three smallest amounts of detail nearby, so that errors in smooth areas next
/// to detail count.
fn least_nearby(amounts: &[f32], width: usize) -> Vec<f32> {
    let height = amounts.len() / width;
    let mut least = Vec::with_capacity(amounts.len());
    for at in 0..amounts.len() {
        let (x, y) = (at % width, at / width);
        let own = amounts[at];
        let mut smallest = [own, 2.0 * own, 2.0 * own];
        for y in [y.checked_sub(STEP), Some(y), Some(y + STEP)] {
            for x in [x.checked_sub(STEP), Some(x), Some(x + STEP)] {
                let (Some(x), Some(y)) = (x, y) else {
                    continue;
                };
                if x >= width || y >= height || y * width + x == at {
                    continue;
                }
                let mut amount = amounts[y * width + x];
                for kept in &mut smallest {
                    if amount < *kept {
                        std::mem::swap(&mut amount, kept);
                    }
                }
            }
        }
        let weighted = smallest.iter().zip(SMALLEST_WEIGHTS);
        least.push(weighted.map(|(amount, weight)| amount * weight).sum());
    }
    least
}

/// How much errors are seen where `amount` of detail hides them.
fn visible(amount: f32, [factor, slope, offset]: [f32; 3]) -> f32 {
    let root = OVERALL * (1.0 + factor / (slope * amount + offset));
    root * root
}

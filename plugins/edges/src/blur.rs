//! A Gaussian blur, in one direction at a time.

use std::sync::Arc;

use crate::near::Near;
use crate::step_filter::Rule;

/// The direction of a blur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    Rows,
    Columns,
}

/// Weighs neighbours. Beyond the edges the picture is mirrored, without
/// repeating the last sample.
pub(crate) struct Blur {
    along: Along,
    /// For the sample itself, the neighbours on both sides, those after them...
    weights: Arc<[f32]>,
}

impl Blur {
    /// `sigma` is the standard deviation, in samples.
    pub(crate) fn new(along: Along, sigma: f32) -> Self {
        // As far as the original looks.
        let radius = ((sigma * 3.0 + 0.5) as usize).max(1);
        let weight = |step: usize| (-((step * step) as f32) / (2.0 * sigma * sigma)).exp();
        let mut weights: Vec<f32> = (0..=radius).map(weight).collect();
        let sum = weights[0] + 2.0 * weights[1..].iter().sum::<f32>();
        for weight in &mut weights {
            *weight /= sum;
        }
        Self {
            along,
            weights: weights.into(),
        }
    }
}

/// The place of a sample in a picture that is mirrored at both ends.
pub(crate) fn mirrored(place: isize, length: usize) -> isize {
    let last = length.cast_signed() - 1;
    if last == 0 {
        return 0;
    }
    let place = place.rem_euclid(2 * last);
    last - (last - place).abs()
}

/// The same in WGSL for source 0, in both directions: `mirror(at)` reads it.
pub(crate) const MIRROR_TEXT: &str = "
fn mirror(at: vec2<i32>) -> f32 {
    let last = source0_size() - 1;
    let period = max(2 * last, vec2(1));
    let place = (at % period + period) % period;
    return source0(last - abs(last - place));
}
";

impl Rule for Blur {
    fn made(&self, near: &Near<'_>) -> f32 {
        let size = near.sources[0].size;
        let (x, y) = (near.x.cast_signed(), near.y.cast_signed());
        let at = |step: isize| match self.along {
            Along::Rows => near.sample(0, mirrored(x + step, size.width), y),
            Along::Columns => near.sample(0, x, mirrored(y + step, size.height)),
        };
        let mut sum = at(0) * self.weights[0];
        for (step, weight) in (1..).zip(&self.weights[1..]) {
            sum += (at(-step) + at(step)) * weight;
        }
        sum
    }

    fn text(&self) -> String {
        let step = match self.along {
            Along::Rows => "vec2(step, 0)",
            Along::Columns => "vec2(0, step)",
        };
        format!(
            "{MIRROR_TEXT}
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = source0(at) * table(0);
    for (var step = 1; step < {}; step++) {{
        sum += (mirror(at - {step}) + mirror(at + {step})) * table(step);
    }}
    return sum;
}}
",
            self.weights.len()
        )
    }

    fn table(&self) -> Option<Arc<[f32]>> {
        Some(Arc::clone(&self.weights))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_repeat_without_the_ends() {
        let places: Vec<isize> = (-5..8).map(|place| mirrored(place, 4)).collect();
        assert_eq!(places, [1, 2, 3, 2, 1, 0, 1, 2, 3, 2, 1, 0, 1]);
        assert_eq!(mirrored(-3, 1), 0);
    }
}

//! Blurring along rows or columns.

use crate::near::Near;
use crate::step_filter::Rule;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Along {
    Rows,
    Columns,
}

/// A Gaussian blur in one direction. The last sample repeats beyond the edges.
#[derive(Clone, Debug)]
pub(crate) struct Blur {
    along: Along,
    /// For the sample itself, the next on both sides, and so on.
    weights: Vec<f32>,
}

impl Blur {
    pub(crate) fn new(along: Along, sigma: f32) -> Self {
        let reach = (4.0 * sigma).ceil() as usize;
        let weigh = |step: usize| (-0.5 * (step as f32 / sigma).powi(2)).exp();
        let mut weights: Vec<f32> = (0..=reach).map(weigh).collect();
        let total = 2.0 * weights.iter().sum::<f32>() - weights[0];
        for weight in &mut weights {
            *weight /= total;
        }
        Self { along, weights }
    }
}

impl Rule for Blur {
    fn made(&self, near: &Near<'_>) -> f32 {
        let at = |step: isize| match self.along {
            Along::Rows => near.at(0, step, 0),
            Along::Columns => near.at(0, 0, step),
        };
        let mut sum = at(0) * self.weights[0];
        for (step, weight) in self.weights.iter().enumerate().skip(1) {
            let step = step.cast_signed();
            sum += (at(-step) + at(step)) * weight;
        }
        sum
    }

    fn text(&self) -> String {
        let step = match self.along {
            Along::Rows => "vec2(1, 0)",
            Along::Columns => "vec2(0, 1)",
        };
        let count = self.weights.len();
        let weights: Vec<String> = self.weights.iter().map(|w| format!("{w:?}")).collect();
        format!(
            "
const WEIGHTS = array<f32, {count}>({});
fn pixel(at: vec2<i32>) -> f32 {{
    var weights = WEIGHTS;
    var sum = source0(at) * weights[0];
    for (var step = 1; step < {count}; step++) {{
        let away = {step} * step;
        sum += (source0(at - away) + source0(at + away)) * weights[step];
    }}
    return sum;
}}
",
            weights.join(", ")
        )
    }
}

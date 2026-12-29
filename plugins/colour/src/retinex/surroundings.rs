//! Comparing places with the mean of their surroundings.
//!
//! The original blurs with a filter that runs along each row and back, which a GPU
//! cannot do. Here wide blurs work on a smaller picture.

use crate::near::Near;
use crate::step_filter::Rule;

/// How to blur a picture on a smaller one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shrunk {
    /// How often to halve it first.
    pub halvings: usize,
    /// How far to blur what is left, in its samples.
    pub sigma: f32,
}

impl Shrunk {
    pub(super) fn new(sigma: f32) -> Self {
        let mut halvings = 0;
        let mut side: f32 = 1.0;
        while sigma >= 6.0 * side {
            side *= 2.0;
            halvings += 1;
        }
        if halvings == 0 {
            return Self { halvings, sigma };
        }
        // Halving blurs by itself, and so does enlarging along straight lines.
        // Variances add up.
        let square = side * side;
        let blurred = (square - 1.0) / 12.0 + square / 6.0;
        Self {
            halvings,
            sigma: ((sigma * sigma - blurred) / square).sqrt(),
        }
    }
}

/// The mean of two by two samples.
pub(super) struct Halved;

impl Rule for Halved {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (x, y) = (near.x.cast_signed() * 2, near.y.cast_signed() * 2);
        let first = near.sample(0, x, y) + near.sample(0, x + 1, y);
        let second = near.sample(0, x, y + 1) + near.sample(0, x + 1, y + 1);
        (first + second) * 0.25
    }

    fn text(&self) -> String {
        "
fn pixel(at: vec2<i32>) -> f32 {
    let first = source0(at * 2) + source0(at * 2 + vec2(1, 0));
    let second = source0(at * 2 + vec2(0, 1)) + source0(at * 2 + vec2(1, 1));
    return (first + second) * 0.25;
}
"
        .to_owned()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Along {
    Rows,
    Columns,
}

/// A Gaussian blur in one direction. The last sample repeats beyond the edges.
#[derive(Clone, Debug)]
pub(super) struct Blur {
    along: Along,
    /// For the sample itself, the next on both sides, and so on.
    weights: Vec<f32>,
}

impl Blur {
    pub(super) fn new(along: Along, sigma: f32) -> Self {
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

/// The mean logarithm of how much brighter source 0 is than its surroundings, which
/// are the other sources.
#[derive(Clone, Debug)]
pub(super) struct Compared {
    /// How often each of the surroundings was halved.
    pub halvings: Vec<usize>,
}

/// A sample of a picture that was halved, along straight lines between its samples.
fn enlarged(near: &Near<'_>, source: usize, halvings: usize) -> f32 {
    if halvings == 0 {
        return near.at(source, 0, 0);
    }
    let side = (1_usize << halvings) as f32;
    let place = |at: usize| {
        let place = (at as f32 + 0.5) / side - 0.5;
        (place.floor() as isize, place - place.floor())
    };
    let ((x, right), (y, down)) = (place(near.x), place(near.y));
    let row = |y: isize| {
        let (one, other) = (near.sample(source, x, y), near.sample(source, x + 1, y));
        one + (other - one) * right
    };
    let (above, below) = (row(y), row(y + 1));
    // In this form a picture of one colour stays exactly as it is.
    above + (below - above) * down
}

impl Rule for Compared {
    fn made(&self, near: &Near<'_>) -> f32 {
        let own = near.at(0, 0, 0);
        let mut sum = 0.0;
        for (number, &halvings) in self.halvings.iter().enumerate() {
            let around = enlarged(near, number + 1, halvings);
            if around > 0.0 {
                sum += (own / around + 1.0).ln();
            }
        }
        sum / self.halvings.len() as f32
    }

    fn text(&self) -> String {
        use std::fmt::Write;
        let mut text = String::new();
        let mut sum = String::new();
        for (number, &halvings) in self.halvings.iter().enumerate() {
            let source = number + 1;
            let side = (1_usize << halvings) as f32;
            write!(
                text,
                "
fn around{source}(at: vec2<i32>) -> f32 {{
    if {halvings} == 0 {{ return source{source}(at); }}
    let place = (vec2<f32>(at) + 0.5) / {side:?} - 0.5;
    let first = vec2<i32>(floor(place));
    let part = place - floor(place);
    let above = between(source{source}(first), source{source}(first + vec2(1, 0)), part.x);
    let one = source{source}(first + vec2(0, 1));
    let below = between(one, source{source}(first + vec2(1, 1)), part.x);
    return between(above, below, part.y);
}}
"
            )
            .expect("a string takes any text");
            writeln!(sum, "    sum += part(own, around{source}(at));")
                .expect("a string takes any text");
        }
        format!(
            "
fn between(one: f32, other: f32, part: f32) -> f32 {{ return one + (other - one) * part; }}
{text}fn part(own: f32, around: f32) -> f32 {{
    if around <= 0.0 {{ return 0.0; }}
    return log(own / around + 1.0);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let own = source0(at);
    var sum = 0.0;
{sum}
    return sum / {:?};
}}
",
            self.halvings.len() as f32
        )
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;
    use revontulet_api::PlaneSize;
    use revontulet_api::SampleFormat;

    use super::*;
    use crate::near::Samples;

    #[test]
    fn halving_and_enlarging_count_as_blur() {
        for sigma in [0.5, 5.9, 6.0, 25.0, 80.0, 250.0, 1000.0_f32] {
            let shrunk = Shrunk::new(sigma);
            let side = (1_usize << shrunk.halvings) as f32;
            let own = (shrunk.sigma * side).powi(2);
            assert!(
                own <= sigma * sigma && own > 0.95 * sigma * sigma,
                "{sigma}"
            );
            assert!(shrunk.sigma < 6.0, "{sigma} leaves {}", shrunk.sigma);
        }
    }

    /// Makes a picture as large as `size` with a rule that reads one.
    fn made(rule: &impl Rule, source: &Samples, size: PlaneSize) -> Samples {
        let mut near = Near {
            sources: vec![source],
            numbers: &[],
            x: 0,
            y: 0,
        };
        rule.make(&mut near, size)
    }

    #[test]
    fn a_shrunk_blur_comes_close_to_a_whole_one() {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 160, 160);
        let size = shape.plane_size(0).expect("it has one plane");
        // A bright block that is far from the edges.
        let is_inside = |x: usize, y: usize| (65..90).contains(&x) && (70..84).contains(&y);
        let block = |place: usize| {
            if is_inside(place % 160, place / 160) {
                1.0
            } else {
                0.2
            }
        };
        let picture = Samples {
            samples: (0..160 * 160).map(block).collect(),
            size,
        };
        for sigma in [7.0, 12.0, 15.0] {
            let whole = made(&Blur::new(Along::Rows, sigma), &picture, size);
            let whole = made(&Blur::new(Along::Columns, sigma), &whole, size);
            let shrunk = Shrunk::new(sigma);
            assert!(shrunk.halvings > 0, "{sigma} is wide");
            let (mut small, mut small_size) = (None, size);
            for _ in 0..shrunk.halvings {
                small_size.width /= 2;
                small_size.height /= 2;
                small = Some(made(
                    &Halved,
                    small.as_ref().unwrap_or(&picture),
                    small_size,
                ));
            }
            let mut small = small.expect("it was halved");
            for along in [Along::Rows, Along::Columns] {
                small = made(&Blur::new(along, shrunk.sigma), &small, small_size);
            }
            for y in 0..160 {
                for x in 0..160 {
                    let near = Near {
                        sources: vec![&small],
                        numbers: &[],
                        x,
                        y,
                    };
                    let found = enlarged(&near, 0, shrunk.halvings);
                    let expected = whole.samples[y * 160 + x];
                    assert!(
                        (found / expected - 1.0).abs() < 0.01,
                        "{sigma} at {x}, {y}: {found}, not {expected}"
                    );
                }
            }
        }
    }
}

//! GMSD, after the paper "Gradient Magnitude Similarity Deviation: A Highly Efficient Perceptual
//! Image Quality Index" by Xue, Zhang, Mou and Bovik (2014).
//!
//! It compares how steep both pictures are at each place, and gives how much that varies over the
//! picture: damage that is not the same everywhere is seen best. With the steepnesses `m` and `n`,
//! they are `(2 m n + C) / (m² + n² + C)` alike. Its loss, 1 less that, varies as much, and is
//! `(m - n)² / (m² + n² + C)`. So nearly equal pictures keep their digits.

use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::passes;
use crate::passes::Total;
use crate::planes::Plane;
use crate::planes::PlaneMeasure;
use crate::planes::Sums;

/// `C`, which keeps flat places alike. White is 1.
const STABILISER: f64 = 170.0 / (255.0 * 255.0);

pub(crate) struct Gmsd {
    halve: GpuShader,
    losses: Total,
    /// The squares of how far the losses are from their mean.
    spread: Total,
}

/// The means of two by two samples. Beyond the edges the last sample repeats.
fn halved(plane: &Plane) -> Plane {
    let (width, height) = (plane.width.div_ceil(2), plane.height.div_ceil(2));
    let mut samples = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let (x, y) = (2 * x, 2 * y);
            let above = plane.near(x, y) + plane.near(x + 1, y);
            samples.push(0.25 * (above + plane.near(x, y + 1) + plane.near(x + 1, y + 1)));
        }
    }
    Plane {
        width,
        height,
        samples,
    }
}

impl Plane {
    /// A sample that can lie beyond the last column or row.
    fn near(&self, x: usize, y: usize) -> f32 {
        self.samples[y.min(self.height - 1) * self.width + x.min(self.width - 1)]
    }

    /// How steep the picture is at a place.
    fn steepness(&self, x: usize, y: usize) -> f64 {
        let sample = |x, y| f64::from(self.near(x, y));
        let (left, above) = (x.saturating_sub(1), y.saturating_sub(1));
        let columns = [left, x, x + 1];
        let rows = [above, y, y + 1];
        let column = |x| rows.map(|y| sample(x, y)).iter().sum::<f64>();
        let row = |y| columns.map(|x| sample(x, y)).iter().sum::<f64>();
        let across = (column(left) - column(x + 1)) / 3.0;
        let down = (row(above) - row(y + 1)) / 3.0;
        across.hypot(down)
    }
}

impl PlaneMeasure for Gmsd {
    const NAME: &'static str = "gmsd";
    const LEAST_SIDE: usize = 1;
    const RESULT: &'static str = "sqrt(sums.x / count)";

    fn new(reading: &str) -> Self {
        let halve = format!(
            "{reading}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let first = 2 * at;
    let samples = array(both(first), both(first + vec2(1, 0)), both(first + vec2(0, 1)),
        both(first + vec2(1, 1)));
    if is_unusable(samples[0]) || is_unusable(samples[1]) || is_unusable(samples[2])
        || is_unusable(samples[3]) {{
        return vec4(0.0, 0.0, 0.0, 1.0);
    }}
    return vec4(0.25 * (samples[0] + samples[1] + samples[2] + samples[3]), 0.0, 0.0);
}}"
        );
        let loss = format!(
            "// A sample of the clip, and how far it is from the original.
fn near(at: vec2<i32>, right: i32, down: i32) -> vec2<f32> {{
    let both = halves(at + vec2(right, down)).xy;
    return vec2(both.x, both.x - both.y);
}}

fn loss(at: vec2<i32>) -> f32 {{
    let above_left = near(at, -1, -1);
    let above_right = near(at, 1, -1);
    let below_left = near(at, -1, 1);
    let below_right = near(at, 1, 1);
    let sides = near(at, -1, 0) - near(at, 1, 0);
    let ends = near(at, 0, -1) - near(at, 0, 1);
    let across = (above_left - above_right + sides + below_left - below_right) / 3.0;
    let down = (above_left - below_left + ends + above_right - below_right) / 3.0;
    let own = vec2(across.x, down.x);
    let apart = vec2(across.y, down.y);
    let original = own - apart;
    let squares = vec2(dot(own, own), dot(original, original));
    // The difference of the two steepnesses, from that of their squares. It is 0 if `apart` is.
    let sum = sqrt(squares.x) + sqrt(squares.y);
    let difference = dot(apart, own + original) / max(sum, 1e-20);
    return difference * difference / (squares.x + squares.y + {STABILISER:?});
}}"
        );
        let losses = format!(
            "{loss}
fn value(at: vec2<i32>) -> vec4<f32> {{ return vec4(loss(at), 0.0, 0.0, halves(at).w); }}"
        );
        // The difference of the mean square and the squared mean would lose digits.
        let spread = format!(
            "{loss}
fn value(at: vec2<i32>) -> vec4<f32> {{
    let size = vec2<f32>(halves_size());
    let apart = loss(at) - losses(vec2(0)).x / (size.x * size.y);
    return vec4(apart * apart, 0.0, 0.0, halves(at).w);
}}"
        );
        Self {
            halve: GpuShader::new(halve).source("own").source("original"),
            losses: Total::new("one + other", &losses, &["halves"]),
            spread: Total::new("one + other", &spread, &["halves", "losses"]),
        }
    }

    fn measure(&self, planes: &[Plane; 2]) -> f64 {
        let [own, original] = planes.each_ref().map(halved);
        let mut losses = Vec::with_capacity(own.samples.len());
        for y in 0..own.height {
            for x in 0..own.width {
                let (own, original) = (own.steepness(x, y), original.steepness(x, y));
                let difference = own - original;
                let squares = own * own + original * original;
                losses.push(difference * difference / (squares + STABILISER));
            }
        }
        let count = losses.len() as f64;
        let mean = losses.iter().sum::<f64>() / count;
        let squares = losses.iter().map(|loss| (loss - mean) * (loss - mean));
        (squares.sum::<f64>() / count).sqrt()
    }

    fn run(&self, work: &mut GpuWork, planes: [&GpuPicture; 2], size: [usize; 2]) -> Sums {
        let size = size.map(|side| side.div_ceil(2));
        let halves = passes::run(work, &self.halve, size, &planes);
        let losses = self.losses.run(work, size, &[&halves]);
        Sums {
            sums: self.spread.run(work, size, &[&halves, &losses]),
            count: size[0] * size[1],
        }
    }
}

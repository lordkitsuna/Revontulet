//! SSIM, after the paper "Image Quality Assessment: From Error Visibility to Structural Similarity"
//! by Wang, Bovik, Sheikh and Simoncelli (2004).
//!
//! In a window around each place, it compares the means, how much both pictures vary, and whether
//! they do so together. The result is the mean of
//! `(2 mx my + A) (2 sxy + B) / ((mx² + my² + A) (sx² + sy² + B))`.
//!
//! Its loss, 1 less that, is calculated here. It is `a + b - a b`, where `a` is
//! `(mx - my)² / (mx² + my² + A)`, and `b` the variance of the difference of both pictures through
//! `sx² + sy² + B`. So the loss of nearly equal pictures keeps its digits. On the GPU, with floats
//! of 32 bits, variances are not the difference of two large numbers either.

use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::passes;
use crate::passes::Total;
use crate::planes::Plane;
use crate::planes::PlaneMeasure;
use crate::planes::Sums;

/// The samples along each side of a window.
const SIDE: usize = 11;
/// Of the bell curve that the samples of a window weigh by.
const DEVIATION: f64 = 1.5;
/// `A` and `B`, which keep the result steady in dark and flat windows. White is 1.
const STABILISERS: [f64; 2] = [0.01 * 0.01, 0.03 * 0.03];

pub(crate) struct Ssim {
    across: GpuShader,
    down: GpuShader,
    losses: Total,
}

/// The blurred numbers of one window.
#[derive(Clone, Copy, Default)]
struct Window {
    own: f64,
    original: f64,
    /// Both squares together.
    squares: f64,
    /// The square of the difference.
    differences: f64,
}

/// Those along one side. Their products are the weights of the window.
fn weights() -> [f64; SIDE] {
    let mut weights = [0.0; SIDE];
    for (at, weight) in weights.iter_mut().enumerate() {
        let distance = (at as f64 - (SIDE / 2) as f64) / DEVIATION;
        *weight = (-0.5 * distance * distance).exp();
    }
    let sum: f64 = weights.iter().sum();
    weights.map(|weight| weight / sum)
}

impl Window {
    fn add(&mut self, other: &Self, weight: f64) {
        self.own += other.own * weight;
        self.original += other.original * weight;
        self.squares += other.squares * weight;
        self.differences += other.differences * weight;
    }

    fn loss(&self) -> f64 {
        let [for_means, for_variances] = STABILISERS;
        let difference = self.own - self.original;
        let means = self.own * self.own + self.original * self.original;
        let apart = difference * difference;
        let brightness = apart / (means + for_means);
        let pattern = (self.differences - apart) / (self.squares - means + for_variances);
        brightness + pattern - brightness * pattern
    }
}

impl PlaneMeasure for Ssim {
    const NAME: &'static str = "ssim";
    const LEAST_SIDE: usize = SIDE;
    const RESULT: &'static str = "1.0 - sums.x / count";

    fn new(reading: &str) -> Self {
        let weights = weights().map(|weight| format!("{:?}", weight as f32));
        let weights = format!(
            "const SIDE = {SIDE};\nconst WEIGHTS = array<f32, SIDE>({});",
            weights.join(", ")
        );
        let across = format!(
            "{reading}\n{weights}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    // How far the samples are from those in the middle. Bright ones would lose digits.
    let middle = both(at + vec2(SIDE / 2, 0));
    let difference = middle.x - middle.y;
    var samples: array<vec3<f32>, SIDE>;
    var means = vec3(0.0);
    for (var i = 0; i < SIDE; i++) {{
        let sample = both(at + vec2(i, 0));
        // No variance is below 0, so this is a mark.
        if is_unusable(sample) {{ return vec4(0.0, 0.0, 0.0, -1e30); }}
        samples[i] = vec3(sample - middle, sample.x - sample.y - difference);
        means += samples[i] * WEIGHTS[i];
    }}
    var variances = vec3(0.0);
    for (var i = 0; i < SIDE; i++) {{
        let apart = samples[i] - means;
        variances += apart * apart * WEIGHTS[i];
    }}
    return vec4(middle.x + means.x, difference + means.z, variances.x + variances.y, variances.z);
}}"
        );
        // The variance of a window is the mean of those of its rows, and the variance of their
        // means.
        let down = format!(
            "{weights}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let middle = vec4(source(at + vec2(0, SIDE / 2)).xy, 0.0, 0.0);
    var rows: array<vec4<f32>, SIDE>;
    var means = vec2(0.0);
    for (var i = 0; i < SIDE; i++) {{
        rows[i] = source(at + vec2(0, i)) - middle;
        means += rows[i].xy * WEIGHTS[i];
    }}
    var variances = vec2(0.0);
    for (var i = 0; i < SIDE; i++) {{
        let own = rows[i].x - means.x;
        let difference = rows[i].y - means.y;
        let original = own - difference;
        let apart = vec2(own * own + original * original, difference * difference);
        variances += (rows[i].zw + apart) * WEIGHTS[i];
    }}
    return vec4(middle.xy + means, variances);
}}"
        );
        let [for_means, for_variances] = STABILISERS;
        let losses = format!(
            "fn value(at: vec2<i32>) -> vec4<f32> {{
    let window = windows(at);
    if window.w < -1e20 {{ return vec4(0.0, 0.0, 0.0, 1.0); }}
    let original = window.x - window.y;
    let means = window.x * window.x + original * original;
    let brightness = window.y * window.y / (means + {for_means:?});
    let pattern = window.w / (window.z + {for_variances:?});
    return vec4(brightness + pattern - brightness * pattern, 0.0, 0.0, 0.0);
}}"
        );
        Self {
            across: GpuShader::new(across).source("own").source("original"),
            down: GpuShader::new(down).vector_source("source"),
            losses: Total::new("one + other", &losses, &["windows"]),
        }
    }

    fn measure(&self, planes: &[Plane; 2]) -> f64 {
        let [own, original] = planes;
        let weights = weights();
        let columns = own.width + 1 - SIDE;
        let rows = own.height + 1 - SIDE;
        // Of the last rows, each in the place of the one that is no longer needed.
        let mut across = [const { Vec::new() }; SIDE];
        let mut loss = 0.0;
        let of_original = original.samples.chunks_exact(original.width);
        let of_both = own.samples.chunks_exact(own.width).zip(of_original);
        for (row, (own, original)) in of_both.enumerate() {
            let last = &mut across[row % SIDE];
            last.clear();
            for (own, original) in own.windows(SIDE).zip(original.windows(SIDE)) {
                let mut window = Window::default();
                for ((&own, &original), weight) in own.iter().zip(original).zip(weights) {
                    let (own, original) = (f64::from(own), f64::from(original));
                    let sample = Window {
                        own,
                        original,
                        squares: own * own + original * original,
                        differences: (own - original) * (own - original),
                    };
                    window.add(&sample, weight);
                }
                last.push(window);
            }
            let Some(first) = (row + 1).checked_sub(SIDE) else {
                continue;
            };
            let mut windows = vec![Window::default(); columns];
            for (i, weight) in weights.into_iter().enumerate() {
                for (window, near) in windows.iter_mut().zip(&across[(first + i) % SIDE]) {
                    window.add(near, weight);
                }
            }
            loss += windows.iter().map(Window::loss).sum::<f64>();
        }
        1.0 - loss / (columns * rows) as f64
    }

    fn run(
        &self,
        work: &mut GpuWork,
        planes: [&GpuPicture; 2],
        [width, height]: [usize; 2],
    ) -> Sums {
        let columns = width + 1 - SIDE;
        let size = [columns, height + 1 - SIDE];
        let across = passes::run(work, &self.across, [columns, height], &planes);
        let windows = passes::run(work, &self.down, size, &[&across]);
        Sums {
            sums: self.losses.run(work, size, &[&windows]),
            count: size[0] * size[1],
        }
    }
}

//! The networks on the GPU.

use std::fmt::Write;

use revontulet_api::GpuShader;

use super::predictor::Predictor;
use super::prescreener::Kind;
use super::prescreener::Prescreener;
use crate::kept;
use crate::kept::Content;

/// Reads the rows that are there as [`Wide`](super::wide::Wide) has them.
const MIRRORED: &str = "
fn mirrored(place: vec2<i32>) -> f32 {
    let last = kept_size() - 1;
    let at = abs(place);
    return kept(max(select(at, 2 * last - at, at > last), vec2(0)));
}
";

/// Writes four marks to a sample: 1 for each sample that needs the predictor, and 0 for the
/// others.
pub(crate) fn screen(content: Content, prescreener: &Prescreener) -> GpuShader {
    let kept = kept::text(content);
    let kind = prescreener.kind();
    let (columns, left) = (kind.columns(), kind.left());
    let count = 4 * columns;
    let marks = match kind {
        Kind::Newer => {
            "
fn marks(at: vec2<i32>) -> vec4<f32> {
    let first = softened(samples(at));
    let second = SECOND_START_SUM;
    return vec4<f32>(second <= vec4(0.0));
}
"
        }
        Kind::Older => {
            "
fn needs_network(at: vec2<i32>) -> f32 {
    let sums = samples(at);
    var first = softened(sums);
    first.x = sums.x;
    let second = softened(SECOND_START_SUM);
    let third = layer(COUNT + 6, first) + layer(COUNT + 10, second) + weight(COUNT + 14);
    return f32(max(third.z, third.w) > max(third.x, third.y));
}
fn marks(at: vec2<i32>) -> vec4<f32> {
    return vec4(
        needs_network(at),
        needs_network(at + vec2(1, 0)),
        needs_network(at + vec2(2, 0)),
        needs_network(at + vec2(3, 0)),
    );
}
"
        }
    };
    let marks = marks.replace(
        "SECOND_START_SUM",
        "layer(COUNT + 1, first) + weight(COUNT + 5)",
    );
    let text = format!(
        "
{kept}
{MIRRORED}
const COUNT = {count};
fn weight(place: i32) -> vec4<f32> {{
    let at = 4 * place;
    return vec4(weights(at), weights(at + 1), weights(at + 2), weights(at + 3));
}}
fn softened(sums: vec4<f32>) -> vec4<f32> {{ return sums / (1.0 + abs(sums)); }}
fn samples(at: vec2<i32>) -> vec4<f32> {{
    var sums = weight(COUNT);
    for (var y = 0; y < 4; y++) {{
        for (var x = 0; x < {columns}; x++) {{
            let sample = mirrored(at + vec2(x - {left}, y - 1));
            sums += sample * weight(y * {columns} + x);
        }}
    }}
    return sums;
}}
fn layer(start: i32, numbers: vec4<f32>) -> vec4<f32> {{
    return numbers.x * weight(start) + numbers.y * weight(start + 1)
        + numbers.z * weight(start + 2) + numbers.w * weight(start + 3);
}}
{marks}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    return marks(vec2(4 * at.x, at.y - i32(is_bottom())));
}}
"
    );
    GpuShader::new(text)
        .source("plane")
        .number("first_row")
        .table("weights")
}

/// Makes the missing samples, and copies the others.
pub(crate) fn finish(
    content: Content,
    prescreener: Option<&Prescreener>,
    predictors: &[Predictor],
) -> GpuShader {
    let (kept, pixel) = (kept::text(content), kept::finish(content));
    let (columns, rows) = predictors[0].size();
    let (length, neurons) = (columns * rows, predictors[0].count());
    let networks = predictors.len();
    let fours = length / 4;
    let mut guesses = String::new();
    let mut sum = Vec::new();
    for number in 0..networks {
        write!(
            guesses,
            "
fn guess_{number}() -> f32 {{
    var guess = 0.0;
    var shares = 0.0;
    for (var i = 0; i < {neurons}; i++) {{
        let biases = weights_{number}(vec2(2 * {fours}, i));
        var weighing = biases.x;
        var guessing = biases.y;
        for (var j = 0; j < {fours}; j++) {{
            weighing += dot(near[j], weights_{number}(vec2(j, i)));
            guessing += dot(near[j], weights_{number}(vec2({fours} + j, i)));
        }}
        let share = exp(clamp(weighing, -80.0, 80.0));
        guess += share * (guessing / (1.0 + abs(guessing)));
        shares += share;
    }}
    if shares > 1e-10 {{ return 5.0 * guess / shares; }}
    return 0.0;
}}
"
        )
        .expect("text can be written to a string");
        sum.push(format!("guess_{number}()"));
    }
    let sum = sum.join(" + ");
    let screened = if prescreener.is_some() {
        "
    if marks(vec2(missing.x / 4, missing.y))[missing.x % 4] == 0.0 {
        let nearest = mirrored(at) + mirrored(at + vec2(0, 1));
        let farther = mirrored(at - vec2(0, 1)) + mirrored(at + vec2(0, 2));
        return nearest * (19.0 / 32.0) - farther * (3.0 / 32.0);
    }
"
    } else {
        ""
    };
    let text = format!(
        "
{kept}
{MIRRORED}
// The samples around, four at a time.
var<private> near: array<vec4<f32>, {fours}>;
{guesses}
fn made(missing: vec2<i32>) -> f32 {{
    let at = missing - vec2(0, i32(is_bottom()));
{screened}
    let start = at + vec2(1 - {columns} / 2, 1 - {rows} / 2);
    let first = mirrored(start);
    var sum = vec4<f32>();
    for (var j = 0; j < {fours}; j++) {{
        let place = start + vec2(4 * (j % {row_fours}), j / {row_fours});
        near[j] = vec4(
            mirrored(place),
            mirrored(place + vec2(1, 0)),
            mirrored(place + vec2(2, 0)),
            mirrored(place + vec2(3, 0)),
        ) - first;
        sum += near[j];
    }}
    let mean = (sum.x + sum.y + sum.z + sum.w) / {length}.0;
    var squares = 0.0;
    for (var j = 0; j < {fours}; j++) {{
        near[j] -= mean;
        squares += dot(near[j], near[j]);
    }}
    let variance = squares / {length}.0;
    if variance <= {epsilon:?} {{ return first + mean; }}
    let spread = sqrt(variance);
    for (var j = 0; j < {fours}; j++) {{ near[j] /= spread; }}
    return first + mean + ({sum}) / {networks}.0 * spread;
}}
{pixel}
",
        row_fours = columns / 4,
        epsilon = f32::EPSILON,
    );
    let mut shader = GpuShader::new(text).source("plane");
    if prescreener.is_some() {
        shader = shader.vector_source("marks");
    }
    for number in 0..networks {
        shader = shader.vector_source(&format!("weights_{number}"));
    }
    shader.number("first_row")
}

/// Puts the numbers of a table in fours, as shaders read those much faster.
pub(crate) fn pack() -> GpuShader {
    let text = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let start = 4 * (at.y * target_size().x + at.x);
    return vec4(numbers(start), numbers(start + 1), numbers(start + 2), numbers(start + 3));
}
";
    GpuShader::new(text).table("numbers")
}

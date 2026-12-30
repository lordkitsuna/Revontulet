//! The same on the GPU.

use revontulet_api::GpuShader;
use revontulet_api::SampleFormat;

use super::followed::Weighting;
use super::samples;
use super::window::Side;

/// Writes how far each block moves, how much it counts, and the sum of the latter up to this
/// frame.
pub(super) fn weighed(weighting: &Weighting) -> GpuShader {
    let rule = match weighting {
        Weighting::Mean(_) => {
            "
fn weight(difference: f32) -> f32 {
    if difference >= strength() { return 0.0; }
    let part = difference / strength();
    return (1.0 - part * part) / (1.0 + part * part);
}
fn total(before: f32, weight: f32) -> f32 { return before + weight; }
"
        }
        Weighting::Replace(_) => {
            "
fn weight(difference: f32) -> f32 { return select(0.0, 1.0, difference < strength()); }
fn total(before: f32, weight: f32) -> f32 { return 1.0; }
"
        }
    };
    let text = format!(
        "{rule}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let weight = weight(differences(at));
    return vec4(right(at), down(at), weight, total(before(at).w, weight));
}}
"
    );
    GpuShader::new(text)
        .source("right")
        .source("down")
        .source("differences")
        .vector_source("before")
        .number("strength")
}

/// The sum before the first frame: the sample itself counts once.
pub(super) fn first() -> GpuShader {
    GpuShader::new("fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(0.0, 0.0, 0.0, 1.0); }")
}

/// Leaves a plane as it is.
pub(super) fn same() -> GpuShader {
    GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }").source("plane")
}

/// Adds the blocks of one frame.
pub(super) fn added(sides: &[Side; 2]) -> GpuShader {
    let text = added_text(sides, "sum");
    declared(text)
}

/// The same for the last frame.
pub(super) fn last(sides: &[Side; 2], limit: f32, sample: SampleFormat) -> GpuShader {
    let limit = limit * samples::step(sample);
    let result = if limit < samples::step(sample) * super::settings::NO_LIMIT {
        format!("min(max(sum, own - {limit:?}), own + {limit:?})")
    } else {
        "sum".to_owned()
    };
    declared(added_text(sides, &result))
}

fn declared(text: String) -> GpuShader {
    GpuShader::new(text)
        .source("plane")
        .source("other")
        .source("before")
        .vector_source("moved")
        .vector_source("totals")
        .table("rising_x")
        .table("rising_y")
}

fn added_text(sides: &[Side; 2], result: &str) -> String {
    let [across, down] = sides;
    let pair = |get: fn(&Side) -> usize| format!("vec2({}, {})", get(across), get(down));
    let (step, count) = (pair(|side| side.step), pair(|side| side.count));
    let (overlap, ratio) = (pair(|side| side.rising.len()), pair(|side| side.ratio));
    format!(
        "
const STEP = {step};
const COUNT = {count};
const OVERLAP = {overlap};
const RATIO = {ratio};

fn cubic(at: f32) -> vec4<f32> {{
    return vec4(
        ((1.0 - 0.5 * at) * at - 0.5) * at,
        (1.5 * at - 2.5) * at * at + 1.0,
        ((2.0 - 1.5 * at) * at + 0.5) * at,
        (0.5 * at - 0.5) * at * at,
    );
}}
fn row(at: vec2<i32>, weights: vec4<f32>) -> f32 {{
    return dot(weights, vec4(
        other(at + vec2(-1, 0)), other(at), other(at + vec2(1, 0)), other(at + vec2(2, 0)),
    ));
}}
fn sample_at(at: vec2<i32>, vector: vec2<f32>) -> f32 {{
    let place = vector / vec2<f32>(4 * RATIO);
    let whole = floor(place);
    let part = place - whole;
    let start = at + vec2<i32>(whole);
    if all(part == vec2(0.0)) {{ return other(start); }}
    let weights = cubic(part.x);
    return dot(cubic(part.y), vec4(
        row(start + vec2(0, -1), weights), row(start, weights),
        row(start + vec2(0, 1), weights), row(start + vec2(0, 2), weights),
    ));
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let own = plane(at);
    let block = min(at / STEP, COUNT - 1);
    let inside = at - block * STEP;
    var weights = vec2(1.0);
    if block.x > 0 && inside.x < OVERLAP.x {{ weights.x = rising_x(inside.x); }}
    if block.y > 0 && inside.y < OVERLAP.y {{ weights.y = rising_y(inside.y); }}
    var sum = before(at);
    for (var i = 0; i < 4; i++) {{
        let back = vec2(i & 1, i >> 1u);
        let weight = select(weights, 1.0 - weights, back == vec2(1));
        if weight.x * weight.y == 0.0 {{ continue; }}
        let moved = moved(block - back);
        if moved.z == 0.0 {{ continue; }}
        let share = weight.x * weight.y * moved.z / totals(block - back).w;
        sum += share * (sample_at(at, moved.xy) - own);
    }}
    return {result};
}}
"
    )
}

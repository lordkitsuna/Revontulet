//! The same on the GPU. Differences are whole numbers there as well, and stay below the
//! `2^24` up to which floats hold those exactly.

use std::fmt::Write;

use revontulet_api::GpuShader;

use super::directions::DIRECTIONS;
use super::directions::Direction;
use super::directions::Levels;
use super::smoothed;
use crate::kept;
use crate::kept::Content;

/// A picture holds four directions.
pub(crate) const GROUPS: usize = DIRECTIONS.len().div_ceil(4);

/// Writes how much rows differ in four directions, plus the same for the next row.
pub(crate) fn differences(group: usize, content: Content, levels: &Levels) -> GpuShader {
    let (kept, level) = (kept::text(content), levels.text());
    let mut parts = [const { String::new() }; 4];
    for (part, direction) in parts.iter_mut().zip(DIRECTIONS.iter().skip(4 * group)) {
        *part = match direction {
            Direction::Whole(offset) => format!("whole(at, {offset})"),
            Direction::Between(offset) => format!("between(at, {offset})"),
        };
    }
    let parts = parts.map(|part| {
        if part.is_empty() {
            "0".to_owned()
        } else {
            part
        }
    });
    let parts = parts.join(", ");
    let text = format!(
        "
{kept}
{level}
fn at_level(at: vec2<i32>, right: i32) -> i32 {{ return level(kept(vec2(at.x + right, at.y))); }}
fn whole(at: vec2<i32>, offset: i32) -> i32 {{
    return abs(at_level(at, offset) - at_level(at + vec2(0, 1), -offset));
}}
fn point(at: vec2<i32>, offset: i32) -> i32 {{
    return between_levels(at_level(at, offset), at_level(at, 0), at_level(at, -offset));
}}
fn between(at: vec2<i32>, offset: i32) -> i32 {{
    return abs(point(at, offset) - point(at + vec2(0, 1), -offset));
}}
fn found(at: vec2<i32>) -> vec4<i32> {{
    if at.y + 1 >= kept_size().y {{ return vec4<i32>(); }}
    return vec4<i32>({parts});
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    return vec4<f32>(found(at) + found(at + vec2(0, 1)));
}}
"
    );
    GpuShader::new(text).source("plane").number("first_row")
}

/// Adds the sums of the row that is so many above.
pub(crate) fn sum(rows: usize) -> GpuShader {
    let weights = weights(rows);
    let (count, reach) = (weights.len(), 3 * rows);
    let shift = 4 * rows;
    let text = format!(
        "
const WEIGHTS = array<i32, {count}>({weights});
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let own = sums(at);
    if at.y < {rows} {{ return own; }}
    var sum = vec4<i32>();
    for (var i = 0; i < {count}; i++) {{
        sum += WEIGHTS[i] * vec4<i32>(sums(at + vec2(i - {reach}, -{rows})));
    }}
    return own + vec4<f32>(sum >> vec4({shift}u));
}}
",
        weights = listed(&weights),
    );
    GpuShader::new(text).vector_source("sums")
}

/// How often each sample counts if sums of seven are made `times` times over.
fn weights(times: usize) -> Vec<i32> {
    let mut weights = vec![1];
    for _ in 0..times {
        let mut next = vec![0; weights.len() + 6];
        for (at, weight) in weights.iter().enumerate() {
            for to in &mut next[at..at + 7] {
                *to += weight;
            }
        }
        weights = next;
    }
    weights
}

fn listed(weights: &[i32]) -> String {
    let weights: Vec<String> = weights.iter().map(i32::to_string).collect();
    weights.join(", ")
}

/// Takes the direction with the least difference.
pub(crate) fn finish(content: Content, levels: &Levels, most: Option<u16>) -> GpuShader {
    let (kept, pixel) = (kept::text(content), kept::finish(content));
    let mean = if most.is_none() {
        "(a + b) * 0.5"
    } else {
        "floor((a + b + 1.0) * 0.5)"
    };
    let point = match most {
        None => "(4.0 * a + 5.0 * b - c) * 0.125".to_owned(),
        Some(most) => format!("clamp(floor((4.0 * a + 5.0 * b - c) * 0.125), 0.0, {most}.0)"),
    };
    let mut cases = String::new();
    for (number, direction) in DIRECTIONS.iter().enumerate() {
        let (name, offset) = match direction {
            Direction::Whole(offset) => ("whole", offset),
            Direction::Between(offset) => ("between", offset),
        };
        writeln!(
            cases,
            "        case {number}: {{ return {name}(at, {offset}); }}"
        )
        .expect("text can be written to a string");
    }
    let (shift, rounding) = (4 + levels.shift(), smoothed::rounding(levels.shift()));
    let count = DIRECTIONS.len();
    let text = format!(
        "
{kept}
fn mean(a: f32, b: f32) -> f32 {{ return {mean}; }}
fn whole(at: vec2<i32>, offset: i32) -> f32 {{
    return mean(kept(at + vec2(offset, 0)), kept(at + vec2(-offset, 1)));
}}
fn point(at: vec2<i32>, offset: i32) -> f32 {{
    let a = kept(at + vec2(offset, 0));
    let b = kept(at);
    let c = kept(at - vec2(offset, 0));
    return {point};
}}
fn between(at: vec2<i32>, offset: i32) -> f32 {{
    return mean(point(at, offset), point(at + vec2(0, 1), -offset));
}}
fn rounded(sum: f32) -> i32 {{ return max(i32(sum) - {rounding}, 0) >> {shift}u; }}
fn best(at: vec2<i32>) -> i32 {{
    var sums = array<vec4<f32>, 3>();
    for (var right = -3; right <= 3; right++) {{
        let place = at + vec2(right, 0);
        sums[0] += sums_a(place);
        sums[1] += sums_b(place);
        sums[2] += sums_c(place);
    }}
    var least = rounded(sums[0][0]);
    var best = 0;
    for (var i = 1; i < {count}; i++) {{
        let difference = rounded(sums[i / 4][i % 4]);
        if difference < least {{
            least = difference;
            best = i;
        }}
    }}
    if least > i32(limit()) {{ return 0; }}
    return best;
}}
fn made(missing: vec2<i32>) -> f32 {{
    // The row above it. A row at the edge has only one beside it.
    let at = missing - vec2(0, i32(is_bottom()));
    if at.y < 0 || at.y + 1 >= kept_size().y {{ return kept(missing); }}
    switch best(at) {{
{cases}        default: {{ return 0.0; }}
    }}
}}
{pixel}
"
    );
    GpuShader::new(text)
        .source("plane")
        .vector_source("sums_a")
        .vector_source("sums_b")
        .vector_source("sums_c")
        .number("first_row")
        .number("limit")
}

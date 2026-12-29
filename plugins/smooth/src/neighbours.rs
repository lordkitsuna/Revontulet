//! What `remove_grain` and `repair` do with the eight samples around another,
//! in Rust and in WGSL. After RemoveGrain and Repair by Kassandro, in the
//! version for VapourSynth by Firesledge.
//!
//! The eight are numbered row by row, so number `n` is opposite of `7 - n`. Four
//! lines go through the middle, each named after the lower of its numbers.
//! On integers every step is exact in 32-bit floats, except the division by 9 in
//! mode 20, whose result is never near a half.

use crate::near::Near;

/// WGSL that sorts the array `all`, which has `count` floats.
pub(crate) fn sort_text(count: usize) -> String {
    format!(
        "
    for (var end = 1; end < {count}; end++) {{
        let value = all[end];
        var place = end;
        while place > 0 {{
            if all[place - 1] <= value {{ break; }}
            all[place] = all[place - 1];
            place--;
        }}
        all[place] = value;
    }}
"
    )
}

/// WGSL versions of the functions below, for the samples of `source`.
pub(crate) fn text(source: &str) -> String {
    TEXT.replace("SOURCE", source)
        .replace("SORT", &sort_text(8))
}

const TEXT: &str = "
struct Range { low: f32, high: f32 }

fn around(at: vec2<i32>) -> array<f32, 8> {
    return array(
        SOURCE(at + vec2(-1, -1)), SOURCE(at + vec2(0, -1)), SOURCE(at + vec2(1, -1)),
        SOURCE(at + vec2(-1, 0)), SOURCE(at + vec2(1, 0)),
        SOURCE(at + vec2(-1, 1)), SOURCE(at + vec2(0, 1)), SOURCE(at + vec2(1, 1)),
    );
}

fn limit(value: f32, range: Range) -> f32 {
    return min(max(value, range.low), range.high);
}

fn range_of(a: f32, b: f32) -> Range {
    return Range(min(a, b), max(a, b));
}

fn including(range: Range, value: f32) -> Range {
    return Range(min(range.low, value), max(range.high, value));
}

fn mean(sum: f32, factor: f32) -> f32 {
    let mean = sum * factor;
    if IS_INTEGER {
        return floor(mean + 0.5);
    }
    return mean;
}

fn lines(near: array<f32, 8>) -> array<Range, 4> {
    var all = near;
    return array(
        range_of(all[0], all[7]),
        range_of(all[1], all[6]),
        range_of(all[2], all[5]),
        range_of(all[3], all[4]),
    );
}

/// The line of the least cost. Of equals it takes the horizontal one first, then
/// the vertical one.
fn cheapest(costs: vec4<f32>) -> i32 {
    let least = min(min(costs.x, costs.y), min(costs.z, costs.w));
    if costs.w == least { return 3; }
    if costs.y == least { return 1; }
    if costs.z == least { return 2; }
    return 0;
}

fn line_cost(value: f32, line: Range, distance: f32, contrast: f32) -> f32 {
    let far = abs(value - limit(value, line));
    return min(distance * far + contrast * (line.high - line.low), 65535.0);
}

fn best_line(value: f32, all: array<Range, 4>, distance: f32, contrast: f32) -> Range {
    var lines = all;
    return lines[cheapest(vec4(
        line_cost(value, lines[0], distance, contrast),
        line_cost(value, lines[1], distance, contrast),
        line_cost(value, lines[2], distance, contrast),
        line_cost(value, lines[3], distance, contrast),
    ))];
}

fn end_cost(value: f32, line: Range) -> f32 {
    return max(abs(value - line.low), abs(value - line.high));
}

fn line_of_nearest_ends(value: f32, all: array<Range, 4>) -> Range {
    var lines = all;
    return lines[cheapest(vec4(
        end_cost(value, lines[0]),
        end_cost(value, lines[1]),
        end_cost(value, lines[2]),
        end_cost(value, lines[3]),
    ))];
}

fn common_range(all: array<Range, 4>) -> Range {
    var lines = all;
    let low = max(max(lines[0].low, lines[1].low), max(lines[2].low, lines[3].low));
    let high = min(min(lines[0].high, lines[1].high), min(lines[2].high, lines[3].high));
    return range_of(low, high);
}

/// The range from the sample of this rank, counted from 0, to the one of the
/// same rank from above.
fn ranked(near: array<f32, 8>, rank: i32) -> Range {
    var all = near;
SORT
    return Range(all[rank], all[7 - rank]);
}
";

/// All numbers between two.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Range {
    pub low: f32,
    pub high: f32,
}

impl Range {
    pub(crate) fn of(a: f32, b: f32) -> Self {
        Self {
            low: a.min(b),
            high: a.max(b),
        }
    }

    /// The same range, made larger to hold `value`.
    pub(crate) fn with(self, value: f32) -> Self {
        Self {
            low: self.low.min(value),
            high: self.high.max(value),
        }
    }

    pub(crate) fn limit(self, value: f32) -> f32 {
        // Unlike `clamp`, this does not panic if a sample is no number.
        value.max(self.low).min(self.high)
    }

    fn contrast(self) -> f32 {
        self.high - self.low
    }
}

/// What a line through the middle costs, to choose one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LineCost {
    /// For each step that the middle is outside of the line's two samples.
    pub distance: f32,
    /// For each step that these are apart.
    pub contrast: f32,
}

/// The samples around the one at `near` in a source.
pub(crate) fn around(near: &Near<'_>, source: usize) -> [f32; 8] {
    [
        near.at(source, -1, -1),
        near.at(source, 0, -1),
        near.at(source, 1, -1),
        near.at(source, -1, 0),
        near.at(source, 1, 0),
        near.at(source, -1, 1),
        near.at(source, 0, 1),
        near.at(source, 1, 1),
    ]
}

pub(crate) fn lines(near: &[f32; 8]) -> [Range; 4] {
    [0, 1, 2, 3].map(|first| Range::of(near[first], near[7 - first]))
}

/// The line of the least cost. Of equals it takes the horizontal one first, then
/// the vertical one.
pub(crate) fn cheapest(costs: [f32; 4]) -> usize {
    let mut best = 3;
    for line in [1, 2, 0] {
        if costs[line] < costs[best] {
            best = line;
        }
    }
    best
}

pub(crate) fn best_line(value: f32, lines: &[Range; 4], cost: LineCost) -> Range {
    let costs = lines.map(|line| {
        let far = (value - line.limit(value)).abs();
        // The original counts in 16 bits.
        (cost.distance * far + cost.contrast * line.contrast()).min(65_535.0)
    });
    lines[cheapest(costs)]
}

pub(crate) fn line_of_nearest_ends(value: f32, lines: &[Range; 4]) -> Range {
    let costs = lines.map(|line| (value - line.low).abs().max((value - line.high).abs()));
    lines[cheapest(costs)]
}

/// What all four lines have in common, or the gap between them.
pub(crate) fn common_range(lines: &[Range; 4]) -> Range {
    let low = lines.iter().map(|line| line.low).fold(f32::MIN, f32::max);
    let high = lines.iter().map(|line| line.high).fold(f32::MAX, f32::min);
    Range::of(low, high)
}

/// The range from the sample of this rank, counted from 0, to the one of the
/// same rank from above.
pub(crate) fn ranked(near: &[f32; 8], rank: usize) -> Range {
    let mut sorted = *near;
    sorted.sort_by(f32::total_cmp);
    Range {
        low: sorted[rank],
        high: sorted[7 - rank],
    }
}

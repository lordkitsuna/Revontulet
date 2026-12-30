//! The same on the GPU.

use revontulet_api::GpuShader;

use super::candidates::DISAGREEMENT_COST;
use super::candidates::DISTANCE_COSTS;
use super::candidates::DISTANCES;
use super::candidates::MOST_DISAGREEMENT;
use crate::blocks::Blocks;
use crate::motion::NOTHING_THERE;
use crate::search::shaders::SHIFTED;

/// Writes the vector of each block of the new frame, as `candidates::Choice::choose`.
pub(super) fn chosen(blocks: &Blocks) -> GpuShader {
    let list = |numbers: [String; DISTANCES.len()]| numbers.join(", ");
    let distances = list(DISTANCES.map(|distance| distance.to_string()));
    let costs = list(DISTANCE_COSTS.map(|cost| format!("{cost}.0")));
    let distance_count = DISTANCES.len();
    // The block itself, and those around at each distance, from both frames.
    let most = 2 * (1 + 9 * distance_count);
    let considered = considered(blocks);
    let text = format!(
        "
const DISTANCES = array<i32, {distance_count}>({distances});
const COSTS = array<f32, {distance_count}>({costs});
var<private> tried: array<vec2<i32>, {most}>;
var<private> count: i32;
{considered}
fn add(at: vec2<i32>, vector: vec2<i32>, price: f32) {{
    for (var i = 0; i < count; i++) {{
        if all(tried[i] == vector) {{ return; }}
    }}
    tried[count] = vector;
    count++;
    consider(at, vector, price);
}}
fn add_block(at: vec2<i32>, from_block: vec2<i32>, price: f32) {{
    add(at, vec2(i32(forward_x(from_block)), i32(forward_y(from_block))), price);
    add(at, -vec2(i32(back_x(from_block)), i32(back_y(from_block))), price);
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    count = 0;
    least = MOST_EVER;
    add_block(at, at, 0.0);
    for (var i = 0; i < {distance_count}; i++) {{
        for (var y = -1; y <= 1; y++) {{
            for (var x = -1; x <= 1; x++) {{
                add_block(at, at + vec2(x, y) * DISTANCES[i], COSTS[i]);
            }}
        }}
    }}
    return vec4(vec2<f32>(best), 0.0, 1.0);
}}
"
    );
    with_frames(text)
        .source("forward_x")
        .source("forward_y")
        .source("back_x")
        .source("back_y")
}

/// The same for `candidates::Choice::agree`.
pub(super) fn agreed(blocks: &Blocks) -> GpuShader {
    let considered = considered(blocks);
    let text = format!(
        "
const AROUND = array<vec2<i32>, 8>(
    vec2(-1, -1), vec2(0, -1), vec2(1, -1), vec2(-1, 0),
    vec2(1, 0), vec2(-1, 1), vec2(0, 1), vec2(1, 1),
);
var<private> near: array<vec2<i32>, 8>;
{considered}
fn price(vector: vec2<i32>) -> f32 {{
    var sum = 0;
    for (var i = 0; i < 8; i++) {{
        let apart = abs(near[i] - vector);
        sum += min(apart.x + apart.y, {MOST_DISAGREEMENT});
    }}
    return f32(sum * {DISAGREEMENT_COST});
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let own = vec2<i32>(chosen(at).xy);
    var is_settled = true;
    for (var i = 0; i < 8; i++) {{
        near[i] = vec2<i32>(chosen(at + AROUND[i]).xy);
        is_settled = is_settled && all(near[i] == own);
    }}
    if is_settled {{ return chosen(at); }}
    least = MOST_EVER;
    consider(at, own, price(own));
    for (var i = 0; i < 8; i++) {{
        var is_new = any(near[i] != own);
        for (var j = 0; j < i; j++) {{ is_new = is_new && any(near[i] != near[j]); }}
        if is_new {{ consider(at, near[i], price(near[i])); }}
    }}
    return vec4(vec2<f32>(best), 0.0, 1.0);
}}
"
    );
    with_frames(text).vector_source("chosen")
}

/// With what [`considered`] needs.
fn with_frames(text: String) -> GpuShader {
    GpuShader::new(text)
        .vector_source("before")
        .vector_source("after")
        .number("steps")
        .number("width")
        .number("height")
}

/// WGSL that keeps the best vector for a block. Its functions match those of
/// `candidates::Choice`.
fn considered(blocks: &Blocks) -> String {
    let (size, step, fours) = (blocks.size, blocks.step, blocks.size / 4);
    format!(
        "
const SIZE = {size};
const FOURS = {fours};
// More than anything costs.
const MOST_EVER = 1e9;
var<private> best: vec2<i32>;
var<private> least: f32;
{SHIFTED}
// The place of a block in a packed picture, in quarters of a sample. Blocks that are farther
// outside than their size only show the edge, wherever they are.
fn packed_place(place: vec2<i32>) -> vec2<i32> {{
    let size = vec2(i32(width()), i32(height()));
    return clamp(place, vec2(-4 * SIZE), 4 * size) + 4 * SIZE;
}}
// Between four samples and those that follow each of them.
fn between(low: vec4<f32>, high: vec4<f32>, x: i32) -> vec4<f32> {{
    let part = f32(x & 3);
    let by = (x >> 2u) & 3;
    let next = select(shifted(low, high, by + 1), high, by == 3);
    return shifted(low, high, by) * (4.0 - part) + next * part;
}}
var<private> starts: array<vec2<i32>, 2>;
var<private> rows: array<array<vec4<f32>, FOURS>, 2>;
var<private> above: array<array<vec4<f32>, FOURS>, 2>;
fn load_rows(y: i32) {{
    let first = vec2(starts[0].x >> 4u, (starts[0].y >> 2u) + y);
    let second = vec2(starts[1].x >> 4u, (starts[1].y >> 2u) + y);
    var low_first = before(first);
    var low_second = after(second);
    for (var i = 0; i < FOURS; i++) {{
        let high_first = before(first + vec2(i + 1, 0));
        let high_second = after(second + vec2(i + 1, 0));
        rows[0][i] = between(low_first, high_first, starts[0].x);
        rows[1][i] = between(low_second, high_second, starts[1].x);
        low_first = high_first;
        low_second = high_second;
    }}
}}
// All numbers are whole and stay below 2^24, which floats hold exactly.
fn difference(place: vec2<i32>, vector: vec2<i32>, most: f32) -> f32 {{
    starts[0] = packed_place(place);
    starts[1] = packed_place(place + vector);
    let parts = vec2<f32>(vec2(starts[0].y & 3, starts[1].y & 3));
    var sum = 0.0;
    load_rows(0);
    for (var y = 0; y < SIZE; y++) {{
        for (var i = 0; i < FOURS; i++) {{
            above[0][i] = rows[0][i];
            above[1][i] = rows[1][i];
        }}
        load_rows(y + 1);
        for (var i = 0; i < FOURS; i++) {{
            let first = above[0][i] * (4.0 - parts.x) + rows[0][i] * parts.x;
            let second = above[1][i] * (4.0 - parts.y) + rows[1][i] * parts.y;
            let apart = abs(floor((first + 8.0) * 0.0625) - floor((second + 8.0) * 0.0625));
            sum += apart.x + apart.y + apart.z + apart.w;
        }}
        if sum >= most {{ break; }}
    }}
    return sum;
}}
fn consider(at: vec2<i32>, vector: vec2<i32>, price: f32) {{
    let place = 4 * {step} * at - ((vector * i32(steps()) + 512) >> vec2(10u));
    let most = least - price;
    if most <= 0.0 {{ return; }}
    let sum = difference(place, vector, most);
    if sum < most {{
        best = vector;
        least = sum + price;
    }}
}}
"
    )
}

/// Writes where the blocks are in one of the frames, and how much that counts. If the frames
/// show different scenes, only the nearer one counts, as it is.
pub(super) fn moved() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let start = vec2(0, 0);
    if max(forward(start), back(start)) >= {NOTHING_THERE:?} {{
        return vec4(0.0, 0.0, share_of_other_scene(), 1.0);
    }}
    return vec4(chosen(at).xy * length_there(), share(), 1.0);
}}
"
    );
    GpuShader::new(text)
        .vector_source("chosen")
        .source("forward")
        .source("back")
        .number("length_there")
        .number("share")
        .number("share_of_other_scene")
}

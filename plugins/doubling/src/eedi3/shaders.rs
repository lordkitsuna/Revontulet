//! The same on the GPU.

use std::fmt::Write;

use revontulet_api::GpuShader;

use super::checked::Limits;
use super::checked::PART_BITS;
use super::checked::WHOLE;
use super::costs::Costs;
use super::costs::WEIGHT_BITS;
use super::costs::WINDOW_BITS;
use super::paths::BLOCK;
use super::paths::MARGIN;
use super::settings::Eedi3Strictness;
use crate::kept;
use crate::kept::Content;

/// `around(at, right, down)`: the sample in the rows around the missing row `at.y`, where `down`
/// is 0 for the one above and 1 for the one below.
fn around(content: Content) -> String {
    format!(
        "
{kept}
fn around(at: vec2<i32>, right: i32, down: i32) -> f32 {{
    let row = clamp(at.y - i32(is_bottom()) + down, 0, kept_size().y - 1);
    return kept(vec2(at.x + right, row));
}}
",
        kept = kept::text(content)
    )
}

/// `sides(group)`: how far to the right four directions go, for each group in a picture.
fn sides(costs: &Costs) -> String {
    format!(
        "
fn sides(group: i32) -> vec4<i32> {{
    return vec4(0, 1, 2, 3) + i32(first()) + 4 * group - {};
}}
",
        costs.distance
    )
}

/// Writes how much the rows around differ along each direction, also beyond their ends.
pub(super) fn differences(content: Content, costs: &Costs) -> GpuShader {
    let text = format!(
        "
{around}
{sides}
{level}
fn pixel(place: vec2<i32>) -> vec4<f32> {{
    let rows = kept_size().y;
    let at = vec2(place.x - {reach}, place.y % rows);
    let left = -2 * sides(place.y / rows);
    var sum = vec4<i32>();
    for (var down = -1; down < 2; down++) {{
        let above = level(around(at, 0, down));
        for (var i = 0; i < 4; i++) {{
            sum[i] += abs(above - level(around(at, left[i], down + 1)));
        }}
    }}
    return vec4<f32>(sum);
}}
",
        around = around(content),
        sides = sides(costs),
        level = costs.levels.text(),
        reach = costs.reach(),
    );
    let shader = GpuShader::new(text).source("plane");
    shader.number("first_row").number("first")
}

/// Adds up those of the samples beside.
pub(super) fn windows(costs: &Costs) -> GpuShader {
    let radius = costs.radius;
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var sum = vec4<f32>();
    for (var i = -{radius}; i <= {radius}; i++) {{ sum += differences(at + vec2(i, 0)); }}
    return sum;
}}
"
    );
    GpuShader::new(text).vector_source("differences")
}

pub(super) fn costs(content: Content, costs: &Costs) -> GpuShader {
    let aside = (0..=costs.distance.cast_signed()).map(|side| costs.aside(side).to_string());
    let aside: Vec<String> = aside.collect();
    let text = format!(
        "
const ASIDE = array<i32, {count}>({aside});
{around}
{sides}
{level}
fn pixel(place: vec2<i32>) -> vec4<f32> {{
    let rows = kept_size().y;
    let at = vec2(place.x, place.y % rows);
    let sides = sides(place.y / rows);
    let above = 2 * level(around(at, 0, 0));
    let below = 2 * level(around(at, 0, 1));
    let there = vec2(place.x + {reach}, place.y);
    var sum = vec4<i32>(windows(there));
    var made = vec4<i32>();
    for (var i = 0; i < 4; i++) {{
        let side = sides[i];
        sum[i] += i32(windows(there + vec2(side, 0))[i]) + i32(windows(there + vec2(2 * side, 0))[i]);
        let both = level(around(at, side, 0)) + level(around(at, -side, 1));
        made[i] = abs(above - both) + abs(below - both);
    }}
    var cost = ({window} * (sum >> vec4({WINDOW_BITS}u))) >> vec4({rest}u);
    cost += ({made} * made) >> vec4({WEIGHT_BITS}u);
    for (var i = 0; i < 4; i++) {{ cost[i] += ASIDE[min(abs(sides[i]), {distance})]; }}
    return vec4<f32>(cost);
}}
",
        around = around(content),
        sides = sides(costs),
        level = costs.levels.text(),
        reach = costs.reach(),
        window = costs.window,
        made = costs.made,
        count = aside.len(),
        aside = aside.join(", "),
        rest = WEIGHT_BITS - WINDOW_BITS,
        distance = costs.distance,
    );
    let shader = GpuShader::new(text).source("plane");
    let shader = shader.vector_source("windows");
    shader.number("first_row").number("first")
}

/// More than any sum of costs.
const NEVER: i32 = 1_000_000_000;

const WRITING: &str = "text can be written to a string";

/// The costs of four directions at sample `x`. There are none behind the last one.
fn costs_of(group: usize, x: &str, costs: &Costs) -> String {
    let (held, count) = (costs.groups_held(), costs.directions());
    let (picture, below) = (group / held, group % held);
    let costs = format!("vec4<i32>(costs_{picture}(vec2({x}, at.y + {below} * i32(rows()))))");
    if 4 * group + 4 <= count {
        return costs;
    }
    let is_real = [0, 1, 2, 3].map(|place| (4 * group + place < count).to_string());
    format!(
        "select(vec4({NEVER}), {costs}, vec4({}))",
        is_real.join(", ")
    )
}

/// Takes the sums of all directions from the sample before to `x`, and writes where each came from.
///
/// Four directions have a variable. A list would be slow: GPUs keep those in their main memory if
/// the place to read is not known beforehand.
fn next_sums(costs: &Costs) -> String {
    let groups = costs.directions().div_ceil(4);
    let mut text = String::new();
    for group in 0..groups {
        let behind = if group + 1 < groups {
            format!("sums_{}.x", group + 1)
        } else {
            NEVER.to_string()
        };
        write!(
            text,
            "        own = sums_{group};
        fewer = vec4(before, own.xyz) + {change};
        more = vec4(own.yzw, {behind}) + {change};
        least = min(own, fewer);
        origin = select(vec4(0u), vec4(1u), fewer < own);
        origin = select(origin, vec4(2u), more < least);
        before = own.w;
        sums_{group} = min(min(least, more), vec4({NEVER})) + {cost};
        word |= dot(origin, vec4(1u, 4u, 16u, 64u)) << {shift}u;
",
            change = costs.change,
            cost = costs_of(group, "x", costs),
            shift = 8 * (group % 4),
        )
        .expect(WRITING);
        if group % 4 == 3 || group + 1 == groups {
            writeln!(
                text,
                "        if x > first {{ origins[(x - first - 1) * {row_words} + {place}] = word; }}
        word = 0u;",
                row_words = costs.directions().div_ceil(16),
                place = group / 4,
            )
            .expect(WRITING);
        }
    }
    text
}

/// Finds the path of each block. Writes its first direction, and then how it changes from sample
/// to sample: 15 digits of 0 to 2 in each float.
pub(super) fn paths(costs: &Costs) -> GpuShader {
    let count = costs.directions();
    let groups = count.div_ceil(4);
    let (mut starts, mut ends) = (String::new(), Vec::new());
    for group in 0..groups {
        let cost = costs_of(group, "start", costs);
        writeln!(starts, "    var sums_{group} = {cost};").expect(WRITING);
        ends.push(format!("sums_{group}"));
    }
    let text = format!(
        "
const COUNT = {count};
const BLOCK = {BLOCK};
// Two bits for each direction: 0 if it stays, 1 if it was one less before, 2 if one more.
var<private> origins: array<u32, {words}>;
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let end = i32(width()) - 1;
    let first = at.x * BLOCK;
    let start = max(first - {MARGIN}, 0);
    let stop = min(first + BLOCK - 1 + {MARGIN}, end);
{starts}    for (var x = start + 1; x <= stop; x++) {{
        var before = {NEVER};
        var word = 0u;
        var own: vec4<i32>;
        var fewer: vec4<i32>;
        var more: vec4<i32>;
        var least: vec4<i32>;
        var origin: vec4<u32>;
{next}    }}
    var number = {distance};
    if stop < end {{
        var ends = array({ends});
        number = 0;
        for (var i = 1; i < COUNT; i++) {{
            if ends[i / 4][i % 4] < ends[number / 4][number % 4] {{ number = i; }}
        }}
    }}
    var steps = vec3<i32>();
    for (var x = first + {last}; x > first; x--) {{
        var step = 0;
        if x <= stop {{
            let word = origins[(x - first - 1) * {row_words} + number / 16];
            let origin = (word >> u32(2 * (number % 16))) & 3u;
            step = select(select(0, 1, origin == 1u), -1, origin == 2u);
        }}
        number -= step;
        let place = x - first - 1;
        if place < BLOCK - 1 {{ steps[place / 15] = steps[place / 15] * 3 + step + 1; }}
    }}
    return vec4<f32>(vec4(number - {distance}, steps));
}}
",
        next = next_sums(costs),
        ends = ends.join(", "),
        row_words = count.div_ceil(16),
        words = (BLOCK - 1 + MARGIN) * count.div_ceil(16),
        distance = costs.distance,
        last = BLOCK - 1 + MARGIN,
    );
    let shader = (0..costs.pictures()).fold(GpuShader::new(text), |shader, number| {
        shader.vector_source(&format!("costs_{number}"))
    });
    shader.number("width").number("rows")
}

/// Writes the direction of each sample.
pub(super) fn directions() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let path = paths(vec2(at.x / {BLOCK}, at.y));
    var direction = i32(path.x);
    var steps = vec3<i32>(path.yzw);
    for (var i = 0; i < at.x % {BLOCK}; i++) {{
        direction += steps[i / 15] % 3 - 1;
        steps[i / 15] /= 3;
    }}
    return f32(direction);
}}
"
    );
    GpuShader::new(text).vector_source("paths")
}

/// `along(at, direction)` and `rounded(sample)`.
fn along(most: Option<u16>) -> String {
    let rounded = most.map_or("sample".to_owned(), |most| {
        format!("clamp(floor(sample + 0.5), 0.0, {most}.0)")
    });
    format!(
        "
fn rounded(sample: f32) -> f32 {{ return {rounded}; }}
fn along(at: vec2<i32>, side: i32) -> f32 {{
    let near = around(at, side, 0) + around(at, -side, 1);
    let reach = 3 * abs(side);
    if at.x < reach || at.x + reach >= kept_size().x {{ return rounded(near * 0.5); }}
    let far = around(at, 3 * side, -1) + around(at, -3 * side, 2);
    return rounded(0.5625 * near - 0.0625 * far);
}}
"
    )
}

pub(super) fn made(content: Content, most: Option<u16>) -> GpuShader {
    let text = format!(
        "
{around}
{along}
fn pixel(at: vec2<i32>) -> f32 {{ return along(at, i32(directions(at))); }}
",
        around = around(content),
        along = along(most),
    );
    let shader = GpuShader::new(text).source("plane").source("directions");
    shader.number("first_row")
}

pub(super) fn checked(
    content: Content,
    limits: &Limits,
    distance: usize,
    has_guide: bool,
    most: Option<u16>,
) -> GpuShader {
    let guide = match (has_guide, content) {
        (false, _) => "along(at, 0)",
        (true, Content::Columns) => "guide(vec2(2 * at.y + 1 - i32(is_bottom()), at.x))",
        (true, _) => "guide(vec2(at.x, 2 * at.y + 1 - i32(is_bottom())))",
    };
    let both = match limits.strictness {
        Eedi3Strictness::Least => "min(sides.x, sides.y)",
        Eedi3Strictness::Mean => "(sides.x + sides.y) * 0.5",
        Eedi3Strictness::Most => "max(sides.x, sides.y)",
    };
    let steep = (0..=distance).map(|reach| limits.steep(reach));
    let mix = if most.is_some() {
        let steep: Vec<String> = steep
            .map(|steep| format!("{}", (steep * WHOLE).floor() as i32))
            .collect();
        format!(
            "
const STEEP = array<i32, {count}>({steep});
fn mixed(difference: f32, change: f32, reach: i32, own: f32, instead: f32) -> f32 {{
    let found = min(max(difference * {by_difference:?}, change * {by_change:?}), {WHOLE:?});
    let part = max(i32(found), STEEP[reach]);
    let sum = ((1 << {PART_BITS}u) - part) * i32(own) + part * i32(instead);
    let missing = max(i32(instead) - i32(own), 0);
    return f32((sum + missing + (1 << {half}u)) >> {PART_BITS}u);
}}
",
            count = steep.len(),
            steep = steep.join(", "),
            by_difference = WHOLE / limits.difference,
            by_change = WHOLE / limits.change,
            half = PART_BITS - 1,
        )
    } else {
        let steep: Vec<String> = steep.map(|steep| format!("{steep:?}")).collect();
        format!(
            "
const STEEP = array<f32, {count}>({steep});
fn mixed(difference: f32, change: f32, reach: i32, own: f32, instead: f32) -> f32 {{
    let found = max(difference / {difference:?}, change / {change:?});
    let part = min(max(found, STEEP[reach]), 1.0);
    return (1.0 - part) * own + part * instead;
}}
",
            count = steep.len(),
            steep = steep.join(", "),
            difference = limits.difference,
            change = limits.change,
        )
    };
    let text = format!(
        "
{around}
{along}
{mix}
fn of_both(sides: vec2<f32>) -> f32 {{ return {both}; }}
fn pixel(at: vec2<i32>) -> f32 {{
    let own = first(at);
    let size = kept_size();
    if at.y < 1 || at.y >= size.y - 1 {{ return own; }}
    let instead = {guide};
    let direction = i32(directions(at));
    let above = i32(directions(at - vec2(0, 1)));
    let below = i32(directions(at + vec2(0, 1)));
    let reach = abs(direction);
    if direction == 0 || (above * direction < 0 && below * direction < 0)
        || (above == 0 && below == 0) || at.x < reach || at.x + reach >= size.x {{
        return instead;
    }}
    let right = vec2(direction, 0);
    let before = made(at + right - vec2(0, 1));
    let after = first(at - right + vec2(0, 1));
    let own_right = first(at + right);
    let own_left = first(at - right);
    let near = vec2(around(at, 0, 0), around(at, 0, 1));
    let near_aside = vec2(around(at, direction, 0), around(at, -direction, 1));
    let found = vec2(before + own_left, own_right + after) * 0.5;
    let changes = abs(vec2(before, after) - near_aside) + abs(vec2(own_right, own_left) - near_aside);
    let change = abs(own - near.x) + abs(own - near.y);
    let more = of_both(abs(changes - vec2(change)));
    return mixed(of_both(abs(found - near)), more, reach, own, instead);
}}
",
        around = around(content),
        along = along(most),
    );
    let shader = GpuShader::new(text).source("plane").source("directions");
    let mut shader = shader.source("first").source("made");
    if has_guide {
        shader = shader.source("guide");
    }
    shader.number("first_row")
}

pub(super) fn finish(content: Content) -> GpuShader {
    let text = format!("{}\n{}", kept::text(content), kept::finish(content));
    let shader = GpuShader::new(text).source("plane").source("made");
    shader.number("first_row")
}

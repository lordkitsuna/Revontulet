//! The same on the GPU, with one shader for each step.
//!
//! All pictures but the output have the rows that are there. In a map for the gaps between
//! them, row `y` is the gap below row `y`, and the last row has no directions.

use revontulet_api::GpuShader;

use super::corners::BLUR;
use super::corners::MARGIN;
use super::corners::WIDE_BLUR;
use super::numbers::LONGEST_GAP;
use super::numbers::Numbers;
use super::settings::Eedi2Settings;
use crate::kept;
use crate::kept::Content;

pub(crate) struct Shaders {
    pub edges: GpuShader,
    pub eroded: GpuShader,
    pub dilated: GpuShader,
    pub joined: GpuShader,
    pub directions: GpuShader,
    pub filtered: GpuShader,
    pub expanded: GpuShader,
    pub checked: GpuShader,
    pub carried_over: GpuShader,
    pub wide_filtered: GpuShader,
    pub wide_expanded: GpuShader,
    pub gaps: GpuShader,
    pub interpolated: GpuShader,
    /// Takes the directions from the picture that `interpolated` writes.
    pub used: GpuShader,
    pub blurred_rows: GpuShader,
    pub blurred_columns: GpuShader,
    pub slopes: GpuShader,
    pub wide_blurred_rows: GpuShader,
    pub wide_blurred_columns: GpuShader,
    pub finish: GpuShader,
}

impl Shaders {
    /// The reach may differ from plane to plane, so it is not taken from `numbers`.
    pub(crate) fn new(settings: &Eedi2Settings, numbers: &Numbers, content: Content) -> Self {
        let basics = basics(numbers);
        let kept = kept::text(content);
        let on_source = |text: &str| {
            GpuShader::new(format!("{basics}{kept}{SOURCE}{text}"))
                .source("plane")
                .number("first_row")
        };
        let on_edges =
            |text: &str| GpuShader::new(format!("{basics}{ON_EDGES}{text}")).source("edges");
        let on_map = |parts: &[&str]| {
            GpuShader::new(format!("{basics}{EDGES}{MAP}{}", parts.concat()))
                .source("directions")
                .source("edges")
        };
        let from = numbers.dilate_from;
        let least = numbers.erode_below;
        Self {
            edges: on_source(&edges(numbers)),
            eroded: on_edges(&format!(
                "fn found(at: vec2<i32>) -> bool {{ return edge(at) && count(at) >= {least}; }}"
            )),
            dilated: on_edges(&format!(
                "fn found(at: vec2<i32>) -> bool {{ return edge(at) || count(at) >= {from}; }}"
            )),
            joined: on_edges(JOINED),
            directions: GpuShader::new(format!(
                "{basics}{kept}{SOURCE}{EDGES}{NEAR}{}",
                directions(numbers.noise)
            ))
            .source("plane")
            .source("edges")
            .number("first_row")
            .number("reach"),
            filtered: on_map(&[ROWS, NEAR, AROUND, FILTERED]),
            expanded: on_map(&[ROWS, NEAR, AROUND, EXPANDED]),
            checked: on_map(&[ROWS, CHECKED]),
            carried_over: on_map(&[NEAR, CARRIED_OVER]),
            wide_filtered: on_map(&[GAPS, NEAR, AROUND, FILTERED]),
            wide_expanded: on_map(&[GAPS, NEAR, AROUND, EXPANDED]),
            gaps: on_map(&[
                GAPS,
                &format!("const LONGEST = {LONGEST_GAP};\n"),
                FILL_GAPS,
            ]),
            interpolated: GpuShader::new(format!(
                "{basics}{kept}{SOURCE}const NOISE = {};\n{INTERPOLATED}",
                numbers.noise
            ))
            .source("plane")
            .source("map")
            .source("wide")
            .number("first_row")
            .number("near"),
            used: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return samples(at).y; }")
                .vector_source("samples"),
            blurred_rows: on_source(&blur(
                &BLUR,
                "u32",
                "vec4(u32(source(at)))",
                "kept_size()",
                "vec2(1, 0)",
            )),
            blurred_columns: blur_of_picture(&BLUR, "u32", "vec2(0, 1)"),
            slopes: GpuShader::new(format!("{basics}{SLOPES}")).vector_source("picture"),
            wide_blurred_rows: blur_of_picture(&WIDE_BLUR, "i32", "vec2(1, 0)"),
            wide_blurred_columns: blur_of_picture(&WIDE_BLUR, "i32", "vec2(0, 1)"),
            finish: finish(settings, &format!("{basics}{kept}{SOURCE}"), content),
        }
    }
}

/// The numbers of a map: see [`Numbers`].
fn basics(numbers: &Numbers) -> String {
    let limits = numbers.limits.map(|limit| limit.to_string()).join(", ");
    format!(
        "
const NONE = {};
const STRAIGHT = {};
const SHIFT = {}u;
const LIMITS = array<i32, 33>({limits});
fn limit_of(direction: i32) -> i32 {{
    return LIMITS[abs(direction - STRAIGHT) >> (2u + SHIFT)];
}}
",
        numbers.none, numbers.straight, numbers.shift
    )
}

/// Reads the rows that are there as whole numbers. `NONE` is also the largest sample.
const SOURCE: &str = "
fn source(at: vec2<i32>) -> i32 { return min(i32(kept(at)), NONE); }
fn mean_above_below(at: vec2<i32>) -> i32 {
    return (source(at) + source(at + vec2(0, 1)) + 1) / 2;
}
";

const EDGES: &str = "
fn edge(at: vec2<i32>) -> bool { return edges(at) > 0.5; }
fn is_inside(at: vec2<i32>) -> bool {
    return all(at >= vec2(1)) && all(at + 1 < edges_size());
}
";

/// The shader has to add `found`.
const ON_EDGES: &str = "
fn edge(at: vec2<i32>) -> bool { return edges(at) > 0.5; }
fn count(at: vec2<i32>) -> i32 {
    var sum = -edges(at);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) { sum += edges(at + vec2(x, y)); }
    }
    return i32(sum);
}
fn pixel(at: vec2<i32>) -> f32 {
    let is_inside = all(at >= vec2(1)) && all(at + 1 < edges_size());
    return f32(is_inside && found(at));
}
";

const JOINED: &str = "
fn found(at: vec2<i32>) -> bool {
    if at.x < 3 || at.x + 3 >= edges_size().x { return edge(at); }
    let a = edge(at + vec2(-3, 0));
    let b = edge(at + vec2(-2, 0));
    let c = edge(at + vec2(-1, 0));
    let d = edge(at + vec2(1, 0));
    let e = edge(at + vec2(2, 0));
    let f = edge(at + vec2(3, 0));
    if edge(at) { return a || b || c || d || e || f; }
    return (d && (a || b || c)) || (e && (b || c)) || (f && c);
}
";

fn edges(numbers: &Numbers) -> String {
    format!(
        "
fn is_flat(at: vec2<i32>) -> bool {{
    let above = source(at - vec2(0, 1));
    let here = source(at);
    let below = source(at + vec2(0, 1));
    let most = max(abs(above - below), max(abs(above - here), abs(here - below)));
    return most < {flat};
}}
fn is_edge(at: vec2<i32>) -> bool {{
    if is_flat(at) || (is_flat(at - vec2(1, 0)) && is_flat(at + vec2(1, 0))) {{ return false; }}
    var sum = 0;
    var squares = 0;
    for (var y = -1; y <= 1; y++) {{
        for (var x = -1; x <= 1; x++) {{
            let value = source(at + vec2(x, y)) >> SHIFT;
            sum += value;
            squares += value * value;
        }}
    }}
    if 9 * squares - sum * sum < {variance} {{ return false; }}
    let above = source(at - vec2(0, 1));
    let left = source(at - vec2(1, 0));
    let here = source(at);
    let right = source(at + vec2(1, 0));
    let below = source(at + vec2(0, 1));
    let across = abs(right - left) >> SHIFT;
    let most = max(abs(above - below), max(abs(above - here), abs(here - below)));
    let along = most >> SHIFT;
    let bends = (abs(left - 2 * here + right) >> SHIFT) + (abs(above - 2 * here + below) >> SHIFT);
    return across * across + along * along >= {steepness} || bends >= {line_contrast};
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let is_inside = all(at >= vec2(1)) && all(at + 1 < kept_size());
    return f32(is_inside && is_edge(at));
}}
",
        flat = 10 << numbers.shift,
        variance = numbers.variance,
        steepness = numbers.steepness,
        line_contrast = numbers.line_contrast,
    )
}

/// Collects numbers in order, to find the middle one and those like it.
const NEAR: &str = "
var<private> ordered: array<i32, 9>;
var<private> ordered_count: i32;
fn add(number: i32) {
    var at = ordered_count;
    while at > 0 && ordered[max(at - 1, 0)] > number {
        ordered[at] = ordered[at - 1];
        at--;
    }
    ordered[at] = number;
    ordered_count++;
}
fn middle() -> i32 {
    let upper = ordered[ordered_count / 2];
    if ordered_count % 2 == 1 { return upper; }
    return (ordered[ordered_count / 2 - 1] + upper + 1) / 2;
}
// The sum, and how many.
fn alike(middle: i32, limit: i32) -> vec2<i32> {
    var found = vec2(0);
    for (var i = 0; i < ordered_count; i++) {
        if abs(ordered[i] - middle) <= limit { found += vec2(ordered[i], 1); }
    }
    return found;
}
fn mean_with(alike: vec2<i32>, middle: i32) -> f32 {
    let count = alike.y + 1;
    return f32((2 * (alike.x + middle) + count) / (2 * count));
}
";

fn directions(noise: i32) -> String {
    format!(
        "
const NOISE = {noise};
fn three(at: vec2<i32>) -> vec3<i32> {{
    return vec3(source(at - vec2(1, 0)), source(at), source(at + vec2(1, 0)));
}}
fn differ(a: vec3<i32>, b: vec3<i32>) -> i32 {{
    let parts = abs(a - b);
    return parts.x + parts.y + parts.z;
}}
fn has_edge(at: vec2<i32>) -> bool {{
    return edge(at - vec2(1, 0)) || edge(at) || edge(at + vec2(1, 0));
}}
fn direction(at: vec2<i32>) -> i32 {{
    let size = kept_size();
    let here = source(at);
    let least = abs(here - source(at + vec2(0, 1))) + abs(here - source(at - vec2(0, 1)));
    let long = min(NOISE * 19, least * 9);
    let short = min(NOISE * 13, least * 6);
    // Between this row and those beside it, with one more above, with one more below, only
    // up, and only down.
    var least_of = array<i32, 5>(short, long, long, short, short);
    var best = array<i32, 5>(-100, -100, -100, -100, -100);
    let last = min(size.x - 2 - at.x, i32(reach()));
    let first = max(1 - at.x, -i32(reach()));
    // Three samples of each row, from two above to two below. Then the same so far to the right
    // in the upper four, and so far to the left in the lower four. Those two move along, so that
    // each step reads one more sample of a row.
    var own = array<vec3<i32>, 5>();
    for (var i = 0; i < 5; i++) {{ own[i] = three(at + vec2(0, i - 2)); }}
    var to_right = array<vec3<i32>, 4>();
    var to_left = array<vec3<i32>, 4>();
    for (var i = 0; i < 4; i++) {{
        to_right[i] = three(at + vec2(first - 1, i - 2));
        to_left[i] = three(at + vec2(1 - first, i - 1));
    }}
    for (var right = first; right <= last; right++) {{
        for (var i = 0; i < 4; i++) {{
            to_right[i] = vec3(to_right[i].yz, source(at + vec2(right + 1, i - 2)));
            to_left[i] = vec3(source(at + vec2(-right - 1, i - 1)), to_left[i].xy);
        }}
        if at.y != 1 && !has_edge(at + vec2(right, -1)) {{ continue; }}
        if at.y != size.y - 2 && !has_edge(at + vec2(-right, 1)) {{ continue; }}
        var up = differ(own[2], to_right[1]) + differ(own[3], to_right[2]);
        var down = differ(own[2], to_left[2]) + differ(own[1], to_left[1]);
        var found = array<i32, 5>(up + down, 1 << 30u, 1 << 30u, 0, 0);
        if at.y > 1 {{
            let back = differ(own[0], to_left[0]);
            let further = differ(own[1], to_right[0]);
            found[1] = found[0] + back + further;
            up += further;
            down += back;
        }}
        if at.y < size.y - 2 {{
            let back = differ(own[4], to_right[3]);
            let further = differ(own[3], to_left[3]);
            found[2] = found[0] + back + further;
            up += back;
            down += further;
        }}
        found[3] = up;
        found[4] = down;
        for (var i = 0; i < 5; i++) {{
            if found[i] < least_of[i] {{
                least_of[i] = found[i];
                best[i] = right;
            }}
        }}
    }}
    for (var i = 0; i < 5; i++) {{
        if best[i] != -100 {{ add(best[i]); }}
    }}
    if ordered_count < 2 {{ return STRAIGHT; }}
    let middle = middle();
    let alike = alike(middle, max((LIMITS[abs(middle)] >> SHIFT) / 4, 2));
    if alike.y < 2 {{ return STRAIGHT; }}
    return STRAIGHT + (alike.x / alike.y) * (4 << SHIFT);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let is_long = edge(at - vec2(1, 0)) || edge(at + vec2(1, 0));
    if !is_inside(at) || !edge(at) || !is_long {{ return f32(NONE); }}
    return f32(direction(at));
}}
"
    )
}

/// Above and below a map there are no directions.
const MAP: &str = "
fn map(at: vec2<i32>) -> i32 {
    if at.y < 0 || at.y >= directions_size().y { return NONE; }
    return i32(directions(at));
}
";

/// For a map of the rows that are there.
const ROWS: &str = "
fn has_edge(at: vec2<i32>) -> bool { return is_inside(at) && edge(at); }
";

/// For a map of the gaps.
const GAPS: &str = "
fn has_edge(at: vec2<i32>) -> bool {
    let size = edges_size();
    let is_gap = at.x >= 1 && at.x + 1 < size.x && at.y >= 0 && at.y + 1 < size.y;
    return is_gap && (edge(at) || edge(at + vec2(0, 1)));
}
";

const AROUND: &str = "
fn add_around(at: vec2<i32>) {
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let found = map(at + vec2(x, y));
            if found != NONE { add(found); }
        }
    }
}
";

const FILTERED: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let here = map(at);
    if !has_edge(at) { return f32(here); }
    add_around(at);
    if ordered_count < 4 { return f32(NONE); }
    let middle = middle();
    let alike = alike(middle, limit_of(middle));
    if alike.y < 4 || (alike.y < 5 && here == NONE) { return f32(NONE); }
    return mean_with(alike, middle);
}
";

const EXPANDED: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let here = map(at);
    if here != NONE || !has_edge(at) { return f32(here); }
    add_around(at);
    if ordered_count < 5 { return f32(here); }
    let middle = middle();
    let alike = alike(middle, limit_of(middle));
    if alike.y < 5 { return f32(here); }
    return mean_with(alike, middle);
}
";

const CHECKED: &str = "
fn is_wrong(at: vec2<i32>, distance: i32, down: i32, limit: i32) -> bool {
    let here = map(at);
    let last = min(directions_size().x - 1 - at.x, max(distance, 0));
    for (var right = max(-at.x, min(distance, 0)); right <= last; right++) {
        let own = map(at + vec2(right, 0));
        let other = map(at + vec2(right, down));
        if own == NONE && other == NONE { return true; }
        if own != NONE && abs(own - here) > limit { return true; }
        if other != NONE && abs(other - here) > limit { return true; }
    }
    return false;
}
fn pixel(at: vec2<i32>) -> f32 {
    let here = map(at);
    if here == NONE || !has_edge(at) { return f32(here); }
    let quarter = (here - STRAIGHT) / 4;
    let limit = max(abs(quarter) * 2, 12 << SHIFT);
    let distance = quarter >> SHIFT;
    if is_wrong(at, distance, -1, limit) && is_wrong(at, -distance, 1, limit) {
        return f32(NONE);
    }
    return f32(here);
}
";

const CARRIED_OVER: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let size = edges_size();
    let is_gap = at.x >= 1 && at.x + 1 < size.x && at.y + 1 < size.y;
    if !is_gap || !(edge(at) || edge(at + vec2(0, 1))) { return f32(NONE); }
    var above = vec3<i32>();
    var below = vec3<i32>();
    for (var x = 0; x < 3; x++) {
        above[x] = map(at + vec2(x - 1, 0));
        below[x] = map(at + vec2(x - 1, 1));
        if above[x] != NONE { add(above[x]); }
        if below[x] != NONE { add(below[x]); }
    }
    if ordered_count < 3 { return f32(NONE); }
    let middle = middle();
    let limit = limit_of(middle);
    // The original compares the last one above with the first one below, too.
    let fits = abs(above - below.xyx) <= vec3(limit);
    let is_fitting = fits | (above == vec3(NONE)) | (below == vec3(NONE));
    let fitting = select(vec3(0), vec3(1), is_fitting);
    let alike = alike(middle, limit);
    if fitting.x + fitting.y + fitting.z < 2 || alike.y < 2 || alike.y + 2 < ordered_count {
        return f32(NONE);
    }
    return mean_with(alike, middle);
}
";

const FILL_GAPS: &str = "
// How far the nearest direction is, or 0 if the edge ends before.
fn distance_to(at: vec2<i32>, toward: i32) -> i32 {
    for (var distance = 1; distance <= LONGEST; distance++) {
        let place = at + vec2(toward * distance, 0);
        if !has_edge(place) { return 0; }
        if map(place) != NONE { return distance; }
    }
    return 0;
}
// How much the directions of a run differ, or -1 if one is missing.
fn spread(first: vec2<i32>, length: i32) -> i32 {
    if first.y < 0 || first.y + 1 >= edges_size().y { return -1; }
    var least = NONE;
    var most = 0;
    for (var right = 0; right <= length; right++) {
        let place = first + vec2(right, 0);
        let found = map(place);
        if found == NONE || !has_edge(place) { return -1; }
        least = min(least, found);
        most = max(most, found);
    }
    return most - least;
}
fn pixel(at: vec2<i32>) -> f32 {
    let here = map(at);
    if here != NONE || !has_edge(at) { return f32(here); }
    let before = distance_to(at, -1);
    if before == 0 { return f32(NONE); }
    let after = distance_to(at, 1);
    let length = before + after;
    if after == 0 || length - 1 > LONGEST { return f32(NONE); }
    let first = at - vec2(before, 0);
    let start = map(first);
    let change = map(at + vec2(after, 0)) - start;
    let above = spread(first - vec2(0, 1), length);
    let below = spread(first + vec2(0, 1), length);
    let steepest = max(abs(start - STRAIGHT), abs(start + change - STRAIGHT));
    let limit = max(max(steepest / 4, 8 << SHIFT), max(above, below));
    let is_short = length - 1 <= min(steepest >> (2u + SHIFT), 6);
    if abs(change) > limit || !(is_short || above >= 0 || below >= 0) { return f32(NONE); }
    return f32(start + (2 * (before - 1) * change + length) / (2 * length));
}
";

/// Writes the sample, and the direction used for it.
const INTERPOLATED: &str = "
fn above(at: vec2<i32>, right: i32) -> i32 { return source(at + vec2(right, 0)); }
fn below(at: vec2<i32>, right: i32) -> i32 { return source(at + vec2(right, 1)); }
fn map_above(at: vec2<i32>, right: i32) -> i32 { return i32(map(at + vec2(right, 0))); }
fn map_below(at: vec2<i32>, right: i32) -> i32 { return i32(map(at + vec2(right, 1))); }
fn is_dark(at: vec2<i32>) -> bool {
    let here = source(at) + (3 << SHIFT);
    return here < max(source(at - vec2(2, 0)), source(at - vec2(1, 0)))
        && here < max(source(at + vec2(2, 0)), source(at + vec2(1, 0)));
}
fn is_bright(at: vec2<i32>) -> bool {
    let here = source(at) - (3 << SHIFT);
    return here > min(source(at - vec2(2, 0)), source(at - vec2(1, 0)))
        && here > min(source(at + vec2(2, 0)), source(at + vec2(1, 0)));
}
fn difference(at: vec2<i32>, right: i32) -> i32 {
    var sum = 0;
    for (var x = -1; x <= 1; x++) {
        sum += abs(above(at, x) - below(at, x - right)) + abs(below(at, x) - above(at, x + right));
    }
    return sum;
}
fn halves(at: vec2<i32>, right: i32) -> vec2<i32> {
    let near = right / 2;
    let far = (right + 1) / 2;
    return vec2(above(at, near) + above(at, far), below(at, -near) + below(at, -far));
}
fn fits(at: vec2<i32>, here: i32, limit: i32, right: i32) -> bool {
    var is_above = false;
    var is_below = false;
    for (var x = -1; x <= 1; x++) {
        let upper = map_above(at, x + right);
        let lower = map_below(at, x - right);
        is_above |= upper != NONE && abs(upper - here) <= limit;
        is_below |= lower != NONE && abs(lower - here) <= limit;
    }
    if !is_above || !is_below { return false; }
    let near = right / 2;
    let far = (right + 1) / 2;
    var halfway = 0;
    for (var x = -1; x <= 1; x++) { halfway += abs(above(at, near + x) - below(at, x - near)); }
    if halfway >= NOISE * 4 { return false; }
    let upper = vec2(map_above(at, near), map_above(at, far));
    let lower = vec2(map_below(at, -near), map_below(at, -far));
    let agree = (abs(upper - lower) <= vec2(limit)) | (abs(upper - lower.yx) <= vec2(limit));
    return any(agree & (upper != vec2(NONE)))
        && any(abs(upper - here) <= vec2(limit))
        && any(abs(lower - here) <= vec2(limit));
}
fn made_at(at: vec2<i32>) -> vec2<i32> {
    let size = kept_size();
    let plain = mean_above_below(at);
    if at.y + 1 >= size.y { return vec2(plain, NONE); }
    let here = i32(wide(at));
    if here == NONE { return vec2(plain, NONE); }
    let limit = limit_of(here);
    let left = i32(wide(at - vec2(1, 0)));
    let next = i32(wide(at + vec2(1, 0)));
    if abs(here - left) > limit && abs(here - next) > limit { return vec2(plain, STRAIGHT); }
    if limit < (9 << SHIFT) {
        var sum = 0;
        var squares = 0;
        for (var y = 0; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let value = source(at + vec2(x, y)) >> SHIFT;
                sum += value;
                squares += value * value;
            }
        }
        if 6 * squares - sum * sum < 576 { return vec2(plain, NONE); }
    }
    let lower = at + vec2(0, 1);
    if at.x > 1 && at.x < size.x - 2 {
        if (is_dark(at) && is_dark(lower)) || (is_bright(at) && is_bright(lower)) {
            return vec2(plain, STRAIGHT);
        }
    }
    let room = size.x - 2 - at.x;
    let direction = (here - STRAIGHT + (2 << SHIFT)) >> (2u + SHIFT);
    // As far to both sides as the picture goes.
    let ends = vec2(direction - 2, direction + 2);
    let held = select(
        min(ends, vec2(min(at.x - 1, room))),
        max(ends, vec2(max(1 - at.x, -room))),
        ends < vec2(0),
    );
    var least = NOISE * 8;
    var best = 0;
    var sample = -1;
    for (var right = held.x; right <= held.y; right++) {
        let found = difference(at, right);
        if found < least && fits(at, here, limit, right) {
            let parts = halves(at, right);
            sample = (parts.x + parts.y + 2) / 4;
            best = right;
            least = found;
        }
    }
    if sample < 0 {
        let a = source(at);
        let b = source(lower);
        least = NOISE * 7;
        let last = min(room, i32(near()));
        for (var right = max(1 - at.x, -i32(near())); right <= last; right++) {
            let parts = halves(at, right);
            let found = difference(at, right) + abs(parts.x - parts.y);
            let middle = (parts.x + parts.y + 2) / 4;
            if found < least && middle >= min(a, b) && middle <= max(a, b) {
                sample = middle;
                best = right;
                least = found;
            }
        }
    }
    if sample < 0 { return vec2(plain, STRAIGHT); }
    return vec2(sample, STRAIGHT + best * (4 << SHIFT));
}
fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(vec2<f32>(made_at(at)), 0.0, 0.0); }
";

/// Blurs one way. `read` gives the numbers of the place `at` as vectors of `whole`, `size` is
/// how many places there are, and `way` leads to the next place.
fn blur(half: &[i32], whole: &str, read: &str, size: &str, way: &str) -> String {
    let weights = half.iter().map(i32::to_string).collect::<Vec<_>>();
    let (count, weights) = (weights.len(), weights.join(", "));
    format!(
        "
const WEIGHTS = array<{whole}, {count}>({weights});
fn level(at: vec2<i32>) -> vec4<{whole}> {{ return {read}; }}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var sum = level(at) * WEIGHTS[0];
    for (var i = 1; i < {count}; i++) {{
        var before = at - i * {way};
        var after = at + i * {way};
        // Beyond the edges the sample on the other side counts twice.
        if any(before < vec2(0)) {{
            before = after;
        }} else if any(after >= {size}) {{
            after = before;
        }}
        sum += (level(before) + level(after)) * WEIGHTS[i];
    }}
    return vec4<f32>((sum + 32768) / 65536);
}}
"
    )
}

fn blur_of_picture(half: &[i32], whole: &str, way: &str) -> GpuShader {
    let read = format!("vec4<{whole}>(picture(at))");
    GpuShader::new(blur(half, whole, &read, "picture_size()", way)).vector_source("picture")
}

const SLOPES: &str = "
fn level(at: vec2<i32>) -> i32 { return i32(picture(at).x); }
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let across = (level(at + vec2(1, 0)) - level(at - vec2(1, 0))) >> SHIFT;
    let along = (level(at - vec2(0, 1)) - level(at + vec2(0, 1))) >> SHIFT;
    return vec4<f32>(vec4(across * across, along * along, across * along, 0) / 2);
}
";

/// Puts the rows together, and drops the directions that turn out wrong.
fn finish(settings: &Eedi2Settings, basics: &str, content: Content) -> GpuShader {
    let changed = if settings.checks_directions {
        "
fn has_changed(at: vec2<i32>, used: i32) -> bool {
    let tidy = i32(tidied(at));
    return abs(tidy - used) > limit_of(tidy);
}
"
    } else {
        "fn has_changed(at: vec2<i32>, used: i32) -> bool { return false; }"
    };
    let corner = if settings.checks_corners {
        format!(
            "
fn is_sharp(at: vec2<i32>) -> bool {{
    let slope = vec4<i32>(slopes(at));
    let sum = u32(slope.x + slope.y);
    // 9 / 100 of the square, rounded up. All at once would not fit 32 bits.
    let square = sum * sum;
    let share = i32(9u * (square / 100u) + (9u * (square % 100u) + 99u) / 100u);
    return slope.x * slope.y - slope.z * slope.z >= 776 + share;
}}
fn is_corner(at: vec2<i32>) -> bool {{
    let margin = vec2({}, {});
    if any(at < margin) || any(at >= kept_size() - vec2(0, 1) - margin) {{ return false; }}
    return is_sharp(at) || is_sharp(at + vec2(0, 1));
}}
",
            MARGIN.0, MARGIN.1
        )
    } else {
        "fn is_corner(at: vec2<i32>) -> bool { return false; }".to_owned()
    };
    let pixel = kept::finish(content);
    let text = format!(
        "
{basics}
{changed}
{corner}
fn made(missing: vec2<i32>) -> f32 {{
    // The row above it. A row at the edge has only one beside it.
    let at = missing - vec2(0, i32(is_bottom()));
    if at.y < 0 || at.y + 1 >= kept_size().y {{ return kept(missing); }}
    let found = samples(at);
    let used = i32(found.y);
    let is_along = used != NONE && used != STRAIGHT;
    if is_along && (has_changed(at, used) || is_corner(at)) {{
        return f32(mean_above_below(at));
    }}
    return found.x;
}}
{pixel}
"
    );
    let mut shader = GpuShader::new(text)
        .source("plane")
        .vector_source("samples");
    if settings.checks_directions {
        shader = shader.source("tidied");
    }
    if settings.checks_corners {
        shader = shader.vector_source("slopes");
    }
    shader.number("first_row")
}

//! The search on the GPU, step by step as in `finder`.

use revontulet_api::GpuShader;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;

use super::finder;
use super::finder::FARTHEST;
use super::levels::MOST;
use super::levels::REACH;
use super::settings::MotionSearchSettings;
use crate::blocks;
use crate::blocks::Blocks;
use crate::motion::NOTHING_THERE;

pub(super) struct Shaders {
    /// Turns samples into 12 bits.
    pub prepared: GpuShader,
    pub prepared_colours: GpuShader,
    pub halved: GpuShader,
    /// The first vectors: from all around in the smallest picture, and in others from the smaller
    /// one or from known motion.
    pub around: GpuShader,
    pub start: GpuShader,
    /// Tries the vectors of neighbours.
    pub round: ForLevels,
    /// Packs samples in fours: as they are, and those halfway to the right, halfway down, and
    /// both.
    pub packed: GpuShader,
    pub packed_between: [GpuShader; 3],
    /// Tries fractions of a sample.
    pub finer: ForLevels,
    /// Adds how much the colours differ.
    pub coloured: GpuShader,
    /// Marks blocks that differ much, and counts them. The second one marks all of them if known
    /// motion says that there is another scene.
    pub differing: GpuShader,
    pub differing_from_known: GpuShader,
    pub summed: GpuShader,
    pub finish: GpuShader,
    /// For frames that are not there.
    pub nothing: GpuShader,
}

/// The smallest picture has nothing to start from, unless motion is known.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum LevelKind {
    Smallest,
    Larger,
}

/// A shader for each kind.
pub(super) struct ForLevels {
    smallest: GpuShader,
    larger: GpuShader,
}

impl ForLevels {
    fn new(make: impl Fn(LevelKind) -> GpuShader) -> Self {
        Self {
            smallest: make(LevelKind::Smallest),
            larger: make(LevelKind::Larger),
        }
    }

    pub(super) fn of(&self, kind: LevelKind) -> &GpuShader {
        match kind {
            LevelKind::Smallest => &self.smallest,
            LevelKind::Larger => &self.larger,
        }
    }
}

/// Which unit vectors have, and what they point into.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Whole,
    Quarter,
}

const HALVED: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let sum = larger(2 * at) + larger(2 * at + vec2(1, 0))
        + larger(2 * at + vec2(0, 1)) + larger(2 * at + vec2(1, 1));
    return floor((sum + 2.0) * 0.25);
}
";

const START: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    prepare(at);
    consider(expected);
    consider(vec2(0, 0));
    var near: array<vec2<i32>, 8>;
    for (var i = 0; i < 8; i++) {
        near[i] = GROWTH * vec2<i32>(coarse(at / GROWTH + AROUND[i]).xy);
        var is_new = any(near[i] != expected);
        for (var j = 0; j < i; j++) { is_new = is_new && any(near[i] != near[j]); }
        if is_new { consider(near[i]); }
    }
    return vec4<f32>(vec4(best, 0));
}
";

const ROUND: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    prepare(at);
    let start = vectors(at);
    begin(vec3<i32>(start.xyz));
    // The neighbours often have the same vector, which has to be tried only once.
    var near: array<vec2<i32>, 8>;
    for (var i = 0; i < 8; i++) {
        near[i] = vec2<i32>(vectors(at + AROUND[i]).xy);
        var is_new = true;
        for (var j = 0; j < i; j++) { is_new = is_new && any(near[i] != near[j]); }
        if is_new { consider(near[i]); }
    }
    let middle = best.xy;
    // Whether all vectors next to it have been tried, and none was better.
    if start.w == 1.0 && all(middle == vec2<i32>(start.xy)) { return start; }
    for (var i = 0; i < 8; i++) { consider(middle + AROUND[i]); }
    return vec4(vec3<f32>(best), select(0.0, 1.0, all(best.xy == middle)));
}
";

const FINER: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    prepare(at);
    let start = vec3<i32>(vectors(at).xyz * vec3(scale(), scale(), 1.0));
    begin(start);
    for (var i = 0; i < 8; i++) { consider(start.xy + i32(step()) * AROUND[i]); }
    return vec4<f32>(vec4(best, 0));
}
";

const SUMMED: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let size = counts_size();
    var sum = 0.0;
    for (var y = 8 * at.y; y < min(8 * at.y + 8, size.y); y++) {
        for (var x = 8 * at.x; x < min(8 * at.x + 8, size.x); x++) {
            sum += counts(vec2(x, y));
        }
    }
    return sum;
}
";

impl Shaders {
    /// `blocks` are those of the full size, and `growth` is that of the plan.
    pub(super) fn new(
        settings: &MotionSearchSettings,
        sample: SampleFormat,
        layout: PlaneLayout,
        blocks: &Blocks,
        growth: i32,
    ) -> Self {
        let samples = finder::samples(settings, layout);
        let search = |unit, kind, text: &str| {
            let text = format!("{}{text}", block(settings, blocks, unit, kind, growth));
            GpuShader::new(text)
                .vector_source("current")
                .vector_source("other")
                .number("width")
                .number("height")
        };
        let with_coarse = |shader: GpuShader, kind: LevelKind| {
            if kind == LevelKind::Smallest {
                shader
            } else {
                shader.vector_source("coarse")
            }
        };
        let around = format!(
            "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    prepare(at);
    consider(vec2(0, 0));
    for (var y = -{REACH}; y <= {REACH}; y++) {{
        for (var x = -{REACH}; x <= {REACH}; x++) {{ consider(vec2(x, y)); }}
    }}
    return vec4<f32>(vec4(best, 0));
}}
"
        );
        let round = |kind| {
            let shader = search(Unit::Whole, kind, ROUND).vector_source("vectors");
            with_coarse(shader, kind)
        };
        let finer = |kind| {
            let shader = search(Unit::Quarter, kind, FINER)
                .vector_source("right")
                .vector_source("down")
                .vector_source("both")
                .vector_source("vectors");
            with_coarse(shader, kind).number("scale").number("step")
        };
        let limit = finder::scene_limit(settings, samples);
        let differing = |or: &str| {
            GpuShader::new(format!(
                "
fn pixel(at: vec2<i32>) -> f32 {{ return select(0.0, 1.0, vectors(at).z > {limit}.0{or}); }}
"
            ))
            .vector_source("vectors")
        };
        Self {
            prepared: prepared(sample),
            prepared_colours: prepared_colours(sample),
            halved: GpuShader::new(HALVED).source("larger"),
            around: search(Unit::Whole, LevelKind::Smallest, &around),
            start: with_coarse(
                search(Unit::Whole, LevelKind::Larger, START),
                LevelKind::Larger,
            ),
            round: ForLevels::new(round),
            packed: packed(blocks, WHOLE),
            packed_between: ["right(at)", "down(at)", "both(at)"]
                .map(|sample| packed(blocks, sample)),
            finer: ForLevels::new(finer),
            coloured: coloured(blocks, layout),
            differing: differing(""),
            differing_from_known: differing(" || known(vec2(0, 0)).z == 1.0")
                .vector_source("known"),
            summed: GpuShader::new(SUMMED).source("counts"),
            finish: finish(settings, blocks, samples),
            nothing: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return value(); }")
                .number("value"),
        }
    }
}

/// Turns samples into 12 bits.
pub(crate) fn prepared(sample: SampleFormat) -> GpuShader {
    const MOST_AND_ONE: f32 = (MOST + 1) as f32;
    let level = match sample.max_value() {
        None => format!("clamp(plane(at), 0.0, 1.0) * {MOST_AND_ONE:?}"),
        // Exact, as it is a power of two. GPUs may divide less exactly than they multiply.
        Some(most) => format!("plane(at) * {:?}", MOST_AND_ONE / (f32::from(most) + 1.0)),
    };
    let text =
        format!("fn pixel(at: vec2<i32>) -> f32 {{ return min(floor({level}), {MOST}.0); }}");
    GpuShader::new(text).source("plane")
}

/// The same for U and V, which are from -0.5 to 0.5 in floats.
fn prepared_colours(sample: SampleFormat) -> GpuShader {
    const STEPS: i32 = MOST + 1;
    if !sample.is_float() {
        return prepared(sample);
    }
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let steps = floor(clamp(plane(at), -0.5, 0.5) * {STEPS}.0);
    return min(steps + {STEPS}.0 * 0.5, {MOST}.0);
}}
"
    );
    GpuShader::new(text).source("plane")
}

/// Adds the differences of both planes with colours, as `levels::Colours` does. Vectors get
/// quarters of a sample as their unit, of which they had one in `scale`.
fn coloured(blocks: &Blocks, layout: PlaneLayout) -> GpuShader {
    let (size, step) = (blocks.size, blocks.step);
    let [across, down] = blocks::ratios(layout, 1);
    // The units in a sample are 4 or 8 in each direction, so dividing by them is a shift.
    let [shift_x, shift_y] = [across, down].map(|ratio| (4 * ratio).ilog2());
    let text = format!(
        "
const RATIO = vec2({across}, {down});
const UNITS = 4 * RATIO;
const SHIFTS = vec2({shift_x}u, {shift_y}u);
fn mixed(four: vec4<f32>, part: vec2<i32>) -> i32 {{
    let samples = vec4<i32>(four);
    let rows = samples.xz * (UNITS.x - part.x) + samples.yw * part.x;
    let sum = rows.x * (UNITS.y - part.y) + rows.y * part.y;
    return (sum + UNITS.x * UNITS.y / 2) >> (SHIFTS.x + SHIFTS.y);
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let vector = vectors(at).xyz * vec3(scale(), scale(), 1.0);
    let corner = at * {step} / RATIO;
    let start = 4 * at * {step} + vec2<i32>(vector.xy);
    var sum = 0;
    for (var y = 0; y < {size} / RATIO.y; y++) {{
        for (var x = 0; x < {size} / RATIO.x; x++) {{
            let place = start + UNITS * vec2(x, y);
            let part = place & (UNITS - 1);
            let first = place >> SHIFTS;
            let u = vec4(
                other_u(first), other_u(first + vec2(1, 0)),
                other_u(first + vec2(0, 1)), other_u(first + vec2(1, 1)),
            );
            let v = vec4(
                other_v(first), other_v(first + vec2(1, 0)),
                other_v(first + vec2(0, 1)), other_v(first + vec2(1, 1)),
            );
            sum += abs(i32(own_u(corner + vec2(x, y))) - mixed(u, part));
            sum += abs(i32(own_v(corner + vec2(x, y))) - mixed(v, part));
        }}
    }}
    return vec4(vector.xy, vector.z + f32(sum), 0.0);
}}
"
    );
    GpuShader::new(text)
        .vector_source("vectors")
        .source("own_u")
        .source("own_v")
        .source("other_u")
        .source("other_v")
        .number("scale")
}

/// WGSL that searches for one block. Its functions match those of `finder::Block`.
fn block(
    settings: &MotionSearchSettings,
    blocks: &Blocks,
    unit: Unit,
    kind: LevelKind,
    growth: i32,
) -> String {
    let (size, step) = (blocks.size, blocks.step);
    let smoothness = usize::from(settings.smoothness) * size * size;
    let units = if unit == Unit::Whole { 1 } else { 4 };
    let expected = if kind == LevelKind::Smallest {
        "vec2(0, 0)".to_owned()
    } else {
        "UNIT * GROWTH * vec2<i32>(coarse(at / GROWTH).xy)".to_owned()
    };
    let rows = match unit {
        Unit::Whole => WHOLE_ROWS,
        Unit::Quarter => FINE_ROWS,
    };
    format!(
        "
const SIZE = {size};
const UNIT = {units};
const GROWTH = {growth};
const FOURS = {fours};
const AROUND = array<vec2<i32>, 8>(
    vec2(-1, -1), vec2(0, -1), vec2(1, -1), vec2(-1, 0),
    vec2(1, 0), vec2(-1, 1), vec2(0, 1), vec2(1, 1),
);
var<private> own: vec2<i32>;
var<private> expected: vec2<i32>;
var<private> best: vec3<i32>;
var<private> least: i32;

fn prepare(at: vec2<i32>) {{
    own = at * {step};
    expected = {expected};
    least = {most};
}}
fn price(vector: vec2<i32>) -> i32 {{
    let far = vec2({FARTHEST});
    let apart = clamp((vector - expected) * (4 / UNIT), -far, far);
    return (min(apart.x * apart.x + apart.y * apart.y, {FARTHEST}) * {smoothness}) >> 6u;
}}
fn begin(vector: vec3<i32>) {{
    best = vector;
    least = vector.z + price(vector.xy);
}}
{SHIFTED}
{rows}
// The samples stay below 4096 and a block has at most 1024, so floats hold all sums exactly.
fn difference(place: vec2<i32>, most: i32) -> i32 {{
    prepare_rows(place);
    let start = own + SIZE;
    var sum = 0.0;
    for (var y = 0; y < SIZE; y++) {{
        begin_row(y);
        var low = current(vec2(start.x >> 2u, start.y + y));
        for (var i = 0; i < FOURS; i++) {{
            let high = current(vec2((start.x >> 2u) + i + 1, start.y + y));
            let apart = abs(shifted(low, high, start.x & 3) - next_four(i, y));
            sum += apart.x + apart.y + apart.z + apart.w;
            low = high;
        }}
        if i32(sum) >= most {{ break; }}
    }}
    return i32(sum);
}}
fn consider(vector: vec2<i32>) {{
    let held = clamp(vector, (-vec2(SIZE) - own) * UNIT, (picture_size() - own) * UNIT);
    // The best one again cannot cost less.
    if least < {most} && all(held == best.xy) {{ return; }}
    let price = price(held);
    let most = least - price;
    if most <= 0 {{ return; }}
    let sum = difference(own * UNIT + held, most);
    if sum < most {{
        best = vec3(held, sum);
        least = sum + price;
    }}
}}
fn picture_size() -> vec2<i32> {{ return vec2(i32(width()), i32(height())); }}
",
        fours = size / 4,
        most = i32::MAX
    )
}

/// To pack samples as they are.
pub(crate) const WHOLE: &str = "picture(at)";

/// WGSL that takes four samples in a row out of a [`packed`] picture.
pub(crate) const SHIFTED: &str = "
// Four samples in a row, of which the first is `by` after the first of `low`.
fn shifted(low: vec4<f32>, high: vec4<f32>, by: i32) -> vec4<f32> {
    let is_far = (by & 2) != 0;
    let four = select(low, vec4(low.zw, high.xy), is_far);
    let next = select(high.x, high.z, is_far);
    return select(four, vec4(four.yzw, next), (by & 1) != 0);
}
";

/// The rows of a block at a whole place.
const WHOLE_ROWS: &str = "
var<private> start: vec2<i32>;
var<private> before: vec4<f32>;
fn prepare_rows(place: vec2<i32>) { start = place + SIZE; }
fn begin_row(y: i32) { before = other(vec2(start.x >> 2u, start.y + y)); }
fn next_four(i: i32, y: i32) -> vec4<f32> {
    let after = other(vec2((start.x >> 2u) + i + 1, start.y + y));
    let four = shifted(before, after, start.x & 3);
    before = after;
    return four;
}
";

/// The rows of a block at a place in quarters of a sample. That is between samples of four
/// pictures: `other`, and those halfway to the `right`, halfway `down`, and `both`. A place
/// between those is the mean of four samples, some of which can be the same.
const FINE_ROWS: &str = "
const CORNERS = array<vec2<i32>, 4>(vec2(0, 0), vec2(1, 0), vec2(0, 1), vec2(1, 1));
var<private> starts: array<vec2<i32>, 4>;
var<private> pictures: array<i32, 4>;
var<private> before: array<vec4<f32>, 4>;
var<private> count: i32;
fn prepare_rows(place: vec2<i32>) {
    let odd = place & vec2(1);
    count = select(4, 1, all(odd == vec2(0)));
    for (var i = 0; i < count; i++) {
        let half = (place >> vec2(1u)) + CORNERS[i] * odd;
        starts[i] = (half >> vec2(1u)) + SIZE;
        pictures[i] = (half.x & 1) + 2 * (half.y & 1);
    }
}
fn four_at(corner: i32, i: i32, y: i32) -> vec4<f32> {
    let at = vec2((starts[corner].x >> 2u) + i, starts[corner].y + y);
    switch pictures[corner] {
        case 0: { return other(at); }
        case 1: { return right(at); }
        case 2: { return down(at); }
        default: { return both(at); }
    }
}
fn begin_row(y: i32) {
    for (var i = 0; i < count; i++) { before[i] = four_at(i, 0, y); }
}
fn next_four(i: i32, y: i32) -> vec4<f32> {
    var sum = vec4(0.0);
    for (var corner = 0; corner < count; corner++) {
        let after = four_at(corner, i + 1, y);
        sum += shifted(before[corner], after, starts[corner].x & 3);
        before[corner] = after;
    }
    if count == 1 { return sum; }
    return floor((sum + 2.0) * 0.25);
}
";

/// Packs four samples in a row into one, which takes fewer reads. A border of one block is
/// added on every side: vectors can point there. `sample` says what to pack. Between samples
/// that is the same as in `Level::doubled`. Beyond the edges there is nothing between.
pub(crate) fn packed(blocks: &Blocks, sample: &str) -> GpuShader {
    let border = blocks.size;
    let text = format!(
        "
fn halfway(four: vec4<f32>) -> f32 {{
    let sum = 9.0 * (four.y + four.z) - (four.x + four.w);
    return clamp(floor((sum + 8.0) * 0.0625), 0.0, {MOST}.0);
}}
fn right(at: vec2<i32>) -> f32 {{
    if at.x < 0 || at.x >= picture_size().x - 1 {{ return picture(at); }}
    return halfway(vec4(
        picture(at - vec2(1, 0)), picture(at), picture(at + vec2(1, 0)), picture(at + vec2(2, 0)),
    ));
}}
fn down(at: vec2<i32>) -> f32 {{
    if at.y < 0 || at.y >= picture_size().y - 1 {{ return picture(at); }}
    return halfway(vec4(
        picture(at - vec2(0, 1)), picture(at), picture(at + vec2(0, 1)), picture(at + vec2(0, 2)),
    ));
}}
fn both(at: vec2<i32>) -> f32 {{
    if at.y < 0 || at.y >= picture_size().y - 1 {{ return right(at); }}
    return halfway(vec4(
        right(at - vec2(0, 1)), right(at), right(at + vec2(0, 1)), right(at + vec2(0, 2)),
    ));
}}
fn sample_at(at: vec2<i32>) -> f32 {{ return {sample}; }}
fn pixel(target_at: vec2<i32>) -> vec4<f32> {{
    let start = vec2(4 * target_at.x, target_at.y) - {border};
    return vec4(
        sample_at(start), sample_at(start + vec2(1, 0)),
        sample_at(start + vec2(2, 0)), sample_at(start + vec2(3, 0)),
    );
}}
"
    );
    GpuShader::new(text).source("picture")
}

/// The size of a picture that [`packed`] makes.
pub(crate) fn packed_size(blocks: &Blocks, width: usize, height: usize) -> [usize; 2] {
    let border = 2 * blocks.size;
    [(width + border).div_ceil(4), height + border]
}

fn finish(settings: &MotionSearchSettings, blocks: &Blocks, samples: usize) -> GpuShader {
    let scale = finder::scale(samples);
    let most = settings.scene_share * (blocks.across * blocks.down) as f32;
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let vector = vectors(at);
    if plane() == 0.0 {{ return vector.x * scale(); }}
    if plane() == 1.0 {{ return vector.y * scale(); }}
    if count(vec2(0, 0)) > {most:?} {{ return {NOTHING_THERE:?}; }}
    return vector.z * {scale:?};
}}
"
    );
    GpuShader::new(text)
        .vector_source("vectors")
        .source("count")
        .number("plane")
        .number("scale")
}

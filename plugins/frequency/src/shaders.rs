//! Filtering a plane on the GPU.
//!
//! It does what [`plane`](crate::plane) does, in another order. A group of blocks covers a
//! plane without overlaps, so its numbers fill a picture of about that size. A sample of
//! such a picture has four floats: two complex numbers, which are four blocks of real
//! numbers, each of another group. That is one round. All rounds use the same pictures.

use std::sync::Arc;

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;

use crate::blocks::Blocks;
use crate::complex::Factor;
use crate::fast_fourier;
use crate::plan::Plan;
use crate::plan::ScaledRule;

/// How many groups a round takes.
const PER_ROUND: usize = 4;

/// The pictures to filter planes of one size with.
pub(crate) struct Scratch {
    size: PlaneSize,
    numbers: GpuPicture,
    frames: Vec<GpuPicture>,
    sums: [GpuPicture; 2],
}

pub(crate) struct Shaders {
    size: usize,
    overlap: usize,
    /// Weighs samples and transforms rows. The second one is for small planes.
    rows: [GpuShader; 2],
    columns: GpuShader,
    /// Transforms frames, filters, and puts the middle one together.
    frequencies: GpuShader,
    columns_back: GpuShader,
    /// Also weighs samples.
    rows_back: GpuShader,
    /// Adds up the blocks. The second one also adds to what is there.
    first_sum: GpuShader,
    sum: GpuShader,
    copy: GpuShader,
    /// 1 turned forward by each part of a circle: `size` real and `size` imaginary parts.
    turns: Arc<[f32]>,
    weights: Arc<[f32]>,
    sigmas: Arc<[f32]>,
    /// The factors of a flat block for rows and columns, like `turns`.
    flat: Arc<[f32]>,
}

/// WGSL to calculate with two complex numbers at once.
const COMPLEX: &str = "
fn turned(numbers: vec4<f32>, factor: vec2<f32>) -> vec4<f32> {
    return numbers * factor.x + vec4(-numbers.y, numbers.x, -numbers.w, numbers.z) * factor.y;
}
";

/// WGSL that adds up one frequency of a list of `size` numbers in `sum`. `read` is the
/// number at `i` and `at` the frequency. `sign` is -1 to transform back.
fn added_up(size: usize, read: &str, at: &str, sign: f32) -> String {
    let factor = format!("vec2(turns(turn), {sign:?} * turns(turn + {size}))");
    if !size.is_multiple_of(2) {
        return format!(
            "
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < {size}; i++) {{
        let turn = (i * {at}) % {size};
        sum += turned({read}, {factor});
    }}"
        );
    }
    // The turns of the second half are those of the first one, or their opposite.
    let half = size / 2;
    format!(
        "
    var sum = vec4<f32>(0.0);
    let sign = f32(1 - 2 * ({at} & 1));
    for (var first = 0; first < {half}; first++) {{
        var i = first;
        var both = {read};
        i += {half};
        both += {read} * sign;
        let turn = i32(u32(first * {at}) % {size}u);
        sum += turned(both, {factor});
    }}"
    )
}

/// The text that transforms a list of `size` numbers along one side of its blocks.
///
/// - `begin` comes first.
/// - `read` is a number, with `STEP` for its place. The list begins at `origin`.
/// - `end` is the result at `STEP`, with `SUM` for what was added up.
struct Transform<'text> {
    size: usize,
    sign: f32,
    /// Whether lists are rows, and not columns.
    is_across: bool,
    begin: &'text str,
    read: &'text str,
    end: &'text str,
}

impl Transform<'_> {
    /// A shader with this text after `functions`, which has to begin with [`COMPLEX`].
    fn shader(&self, functions: &str) -> GpuShader {
        let &Self {
            size,
            is_across,
            begin,
            ..
        } = self;
        if !fast_fourier::is_fast(size) {
            let place = if is_across { "at.x" } else { "at.y" };
            let before = if is_across {
                "vec2(place, 0)"
            } else {
                "vec2(0, place)"
            };
            let sum = added_up(size, &self.read.replace("STEP", "i"), "place", self.sign);
            let end = self.end.replace("STEP", "place").replace("SUM", "sum");
            return GpuShader::new(format!(
                "{functions}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let place = {place} % {size};
    let origin = at - {before};
{begin}{sum}
    return {end};
}}
"
            ));
        }
        let (lines, results) = fast_fourier::transform(size, self.read, self.sign.into());
        let ends = results.iter().enumerate().map(|(step, sum)| {
            let end = self.end.replace("STEP", &step.to_string());
            end.replace("SUM", sum)
        });
        let ends = ends.collect::<Vec<_>>().join(", ");
        let shader = GpuShader::new(format!(
            "{functions}
fn pixels(at: vec2<i32>) -> array<vec4<f32>, {size}> {{
    let origin = at;
{begin}{lines}    return array({ends});
}}
"
        ));
        if is_across {
            shader.block(size, 1)
        } else {
            shader.block(1, size)
        }
    }
}

fn as_table(factors: &[Factor]) -> Arc<[f32]> {
    let real = factors.iter().map(|factor| factor.real);
    let imaginary = factors.iter().map(|factor| factor.imaginary);
    real.chain(imaginary).collect()
}

impl Shaders {
    pub(crate) fn new(plan: &Plan) -> Self {
        let size = plan.size;
        let step = size - plan.overlap;
        let turns: Vec<Factor> = (0..size)
            .map(|step| Factor::turn(-(step as f64) / size as f64))
            .collect();
        let nothing = vec![
            Factor {
                real: 0.0,
                imaginary: 0.0
            };
            size
        ];
        let flat = plan.flat.as_ref().map_or(&nothing, |flat| &flat.space);
        Self {
            size,
            overlap: plan.overlap,
            rows: [false, true].map(|is_small| rows(size, step, is_small)),
            columns: columns(size, 1.0),
            frequencies: frequencies(plan),
            columns_back: columns(size, -1.0),
            rows_back: rows_back(size),
            first_sum: sum(size, step, false),
            sum: sum(size, step, true),
            copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
                .source("plane"),
            turns: as_table(&turns),
            weights: plan.weights.iter().copied().collect(),
            sigmas: plan.sigmas.clone(),
            flat: as_table(flat),
        }
    }

    pub(crate) fn copy(&self, work: &mut GpuWork, plane: &GpuPicture, output: &GpuPicture) {
        work.run(GpuPass::new(&self.copy, output).read(plane));
    }

    /// `frames` is the number of frames to look at.
    fn scratch(&self, work: &mut GpuWork, size: PlaneSize, frames: usize) -> Scratch {
        let count = |length| Blocks::new(length, self.size, self.overlap).count * self.size;
        let (width, height) = (count(size.width), count(size.height));
        Scratch {
            size,
            numbers: work.vector_scratch(width, height),
            frames: (0..frames)
                .map(|_| work.vector_scratch(width, height))
                .collect(),
            sums: [0, 1].map(|_| work.scratch(size.width, size.height)),
        }
    }

    /// Filters the middle one of the planes. `scale` turns samples into steps of 8-bit
    /// video. `scratch` has the pictures of the plane before. They are used again if the
    /// size is the same.
    pub(crate) fn filter(
        &self,
        work: &mut GpuWork,
        planes: &[GpuPicture],
        size: PlaneSize,
        output: &GpuPicture,
        scale: f32,
        scratch: &mut Option<Scratch>,
    ) {
        let usable = scratch.take().filter(|scratch| scratch.size == size);
        let scratch = scratch.insert(match usable {
            Some(usable) => usable,
            None => self.scratch(work, size, planes.len()),
        });
        let Scratch {
            numbers,
            frames,
            sums,
            ..
        } = scratch;
        let across = Blocks::new(size.width, self.size, self.overlap);
        let down = Blocks::new(size.height, self.size, self.overlap);
        // Blocks begin less than one block before the plane, and end less than two behind it.
        let is_small = size.width.min(size.height) <= 2 * self.size;
        let rows = &self.rows[usize::from(is_small)];
        let rounds = (across.groups * down.groups).div_ceil(PER_ROUND);
        for round in 0..rounds {
            let placed = |pass: GpuPass| {
                pass.number(round as f32)
                    .number(across.start as f32)
                    .number(down.start as f32)
            };
            for (plane, frame) in planes.iter().zip(&*frames) {
                let pass = placed(GpuPass::new(rows, numbers).read(plane));
                work.run(pass.number(scale).table(&self.turns).table(&self.weights));
                let pass = GpuPass::new(&self.columns, frame).read(numbers);
                work.run(pass.table(&self.turns));
            }
            let mut pass = GpuPass::new(&self.frequencies, numbers);
            for frame in &*frames {
                pass = pass.read(frame);
            }
            work.run(pass.table(&self.sigmas).table(&self.flat));
            let pass = GpuPass::new(&self.columns_back, &frames[0]).read(numbers);
            work.run(pass.table(&self.turns));
            let pass = GpuPass::new(&self.rows_back, numbers).read(&frames[0]);
            work.run(pass.table(&self.turns).table(&self.weights));
            let is_last = round + 1 == rounds;
            let target = if is_last { output } else { &sums[round % 2] };
            let shader = if round == 0 {
                &self.first_sum
            } else {
                &self.sum
            };
            let mut pass = GpuPass::new(shader, target).read(numbers);
            if round > 0 {
                pass = pass.read(&sums[(round + 1) % 2]);
            }
            work.run(placed(pass).number(if is_last { 1.0 / scale } else { 1.0 }));
        }
    }
}

/// The groups of a round, as WGSL. `begin(i)` is where the first block of the group with
/// number `i` of the round begins.
fn groups(size: usize, step: usize) -> String {
    let groups = size.div_ceil(step);
    format!(
        "
const SIZE = {size};
const APART = {};
fn is_group(i: i32) -> bool {{ return {PER_ROUND} * i32(round()) + i < {}; }}
fn begin(i: i32) -> vec2<i32> {{
    let group = {PER_ROUND} * i32(round()) + i;
    return vec2(i32(left()), i32(top())) + vec2(group % {groups}, group / {groups}) * {step};
}}
",
        groups * step,
        groups * groups,
    )
}

/// WGSL for [`mirrored`](crate::blocks::mirrored), for two directions at once.
/// `is_small` is for planes so small that a block can go beyond both edges.
fn mirrored(is_small: bool) -> &'static str {
    if is_small {
        "
fn mirrored(place: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    let last = max(size - 1, vec2(1, 1));
    let folded = abs(place) % (2 * last);
    return min(min(folded, 2 * last - folded), size - 1);
}
"
    } else {
        "
fn mirrored(place: vec2<i32>, size: vec2<i32>) -> vec2<i32> {
    let last = size - 1;
    return last - abs(last - abs(place));
}
"
    }
}

/// Takes samples from the plane, weighs them, and transforms rows of blocks.
fn rows(size: usize, step: usize, is_small: bool) -> GpuShader {
    let text = format!(
        "{COMPLEX}{}{}
var<private> begins: array<vec2<i32>, {PER_ROUND}>;
fn samples(x: i32) -> vec4<f32> {{
    let size = plane_size();
    var samples = vec4<f32>(0.0);
    for (var i = 0; i < {PER_ROUND}; i++) {{
        if is_group(i) {{ samples[i] = plane(mirrored(begins[i] + vec2(x, 0), size)); }}
    }}
    return samples * weights(x);
}}
",
        mirrored(is_small),
        groups(size, step),
    );
    let transform = Transform {
        size,
        sign: 1.0,
        is_across: true,
        begin: &format!(
            "    let down = at.y % SIZE;
    for (var i = 0; i < {PER_ROUND}; i++) {{
        begins[i] = begin(i) + at / SIZE * APART + vec2(0, down);
    }}
"
        ),
        read: "samples(STEP)",
        end: "SUM * weights(down) * scale()",
    };
    let shader = transform.shader(&text).source("plane");
    placed(shader)
        .number("scale")
        .table("turns")
        .table("weights")
}

/// Declares the numbers that [`groups`] needs.
fn placed(shader: GpuShader) -> GpuShader {
    shader.number("round").number("left").number("top")
}

/// Transforms columns of blocks: forward, or back if `sign` is -1.
fn columns(size: usize, sign: f32) -> GpuShader {
    let transform = Transform {
        size,
        sign,
        is_across: false,
        begin: "",
        read: "numbers(origin + vec2(0, STEP))",
        end: "SUM",
    };
    let shader = transform.shader(COMPLEX).vector_source("numbers");
    shader.table("turns")
}

/// Transforms rows of blocks back, and weighs samples.
fn rows_back(size: usize) -> GpuShader {
    let transform = Transform {
        size,
        sign: -1.0,
        is_across: true,
        begin: &format!("    let down = at.y % {size};\n"),
        read: "numbers(origin + vec2(STEP, 0))",
        end: "SUM * weights(STEP) * weights(down)",
    };
    let shader = transform.shader(COMPLEX).vector_source("numbers");
    shader.table("turns").table("weights")
}

/// WGSL for [`ScaledRule::factor`], for two numbers at once.
fn rule_text(rule: ScaledRule) -> String {
    let result = match rule {
        ScaledRule::Wiener { power } => {
            let factor = "max((power - sigma) / (power + TINY), vec2(0.0))";
            if power == 1.0 {
                factor.to_owned()
            } else {
                format!("pow({factor}, vec2({power:?}))")
            }
        }
        ScaledRule::Threshold => "select(vec2(0.0), vec2(1.0), power >= vec2(sigma))".to_owned(),
        ScaledRule::Multiply => "vec2(sigma)".to_owned(),
        ScaledRule::MultiplyRange {
            least,
            most,
            outside,
        } => format!(
            "select(vec2({outside:?}), vec2(sigma), \
             (power >= vec2({least:?})) & (power <= vec2({most:?})))"
        ),
        ScaledRule::Enhance { least, most } => format!(
            "sigma * sqrt(power * {most:?} / ((power + {least:?}) * (power + {most:?}) + TINY))"
        ),
    };
    format!(
        "
const TINY = 1e-15;
fn factors(power: vec2<f32>, sigma: f32) -> vec2<f32> {{ return {result}; }}
"
    )
}

/// Transforms frames, filters all frequencies, and puts the middle frame together.
fn frequencies(plan: &Plan) -> GpuShader {
    use std::fmt::Write;

    let (size, frames) = (plan.size, plan.frames);
    let complex = |factor: Factor| format!("vec2({:?}, {:?})", factor.real, factor.imaginary);
    let mut loads = String::new();
    for (frame, weight) in plan.time_weights.iter().enumerate() {
        write!(
            loads,
            "
    let own{frame} = frame{frame}(at) * {weight:?};
    let mirror{frame} = frame{frame}(opposite) * {weight:?};
    mean += frame{frame}(at - place) * {weight:?};"
        )
        .expect("a string takes all text");
    }
    let middle = frames / 2;
    for t in 0..frames {
        let mut own = String::new();
        let mut mirror = String::new();
        for frame in 0..frames {
            let turn = Factor::turn(-((t * frame % frames) as f64) / frames as f64);
            let plus = if frame == 0 { "" } else { " + " };
            write!(own, "{plus}turned(own{frame}, {})", complex(turn))
                .expect("a string takes all text");
            write!(
                mirror,
                "{plus}turned(mirror{frame}, {})",
                complex(turn.conjugate())
            )
            .expect("a string takes all text");
        }
        let nothing = Factor {
            real: 0.0,
            imaginary: 0.0,
        };
        let flat = plan.flat.as_ref().map_or(nothing, |flat| flat.time[t]);
        let back = Factor::turn((t * middle % frames) as f64 / frames as f64);
        write!(
            loads,
            "
    sum += turned(filtered(
        {own},
        {mirror},
        turned(mean, {}), turned(mean, {}), place, {}
    ), {});",
            complex(flat),
            complex(flat.conjugate()),
            t.min(frames - t),
            complex(back),
        )
        .expect("a string takes all text");
    }
    let text = format!(
        "{COMPLEX}{}
const SIZE = {size};
const HALF = {};
const OTHER = vec4(1.0, -1.0, 1.0, -1.0);
fn powers(numbers: vec4<f32>) -> vec2<f32> {{
    return numbers.xz * numbers.xz + numbers.yw * numbers.yw;
}}
fn filtered(
    with_mean: vec4<f32>,
    mirror_with_mean: vec4<f32>,
    mean: vec4<f32>,
    mirror_mean: vec4<f32>,
    place: vec2<i32>,
    t: i32
) -> vec4<f32> {{
    let across = vec2(flat(place.x), flat(place.x + SIZE));
    let down = vec2(flat(place.y), flat(place.y + SIZE));
    let kept = turned(turned(mean, across), down);
    let own = with_mean - kept;
    let conjugate = vec2(1.0, -1.0);
    let mirror_kept = turned(turned(mirror_mean, across * conjugate), down * conjugate);
    let mirror = (mirror_with_mean - mirror_kept) * OTHER;
    // The first block of each pair, and the second one times i.
    let first = (own + mirror) * 0.5;
    let second = (own - mirror) * 0.5;
    let near = min(place, SIZE - place);
    let sigma = sigmas((t * HALF + near.y) * HALF + near.x);
    return kept + first * factors(powers(first), sigma).xxyy
        + second * factors(powers(second), sigma).xxyy;
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let place = at % SIZE;
    let opposite = at - place + select(SIZE - place, vec2(0, 0), place == vec2(0, 0));
    var mean = vec4<f32>(0.0);
    var sum = vec4<f32>(0.0);{loads}
    // The weight of the middle frame counts again.
    return sum * {:?};
}}
",
        rule_text(plan.rule),
        size / 2 + 1,
        plan.time_weights[middle],
    );
    let mut shader = GpuShader::new(text);
    for frame in 0..frames {
        shader = shader.vector_source(&format!("frame{frame}"));
    }
    shader.table("sigmas").table("flat")
}

/// Adds up the blocks of a round at each sample of the plane.
fn sum(size: usize, step: usize, has_before: bool) -> GpuShader {
    let before = if has_before { "before(at)" } else { "0.0" };
    let text = format!(
        "{}
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = {before};
    for (var i = 0; i < {PER_ROUND}; i++) {{
        let distance = at - begin(i);
        if !is_group(i) || any(distance < vec2(0, 0)) {{ continue; }}
        let place = distance % APART;
        if any(place >= vec2(SIZE, SIZE)) {{ continue; }}
        sum += numbers(distance / APART * SIZE + place)[i];
    }}
    return sum * scale();
}}
",
        groups(size, step)
    );
    let mut shader = GpuShader::new(text).vector_source("numbers");
    if has_before {
        shader = shader.source("before");
    }
    placed(shader).number("scale")
}

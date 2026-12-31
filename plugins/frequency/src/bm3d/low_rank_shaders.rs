//! [`low_rank`](super::low_rank) on the GPU.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::grouping::LowRank;
use super::settings::SIZE;

/// Rows of a group's mix: one for each block, and one for how much the group counts.
const MIX_ROWS: usize = 9;

pub(crate) struct LowRankShaders {
    products: GpuShader,
    mix: GpuShader,
    weights: GpuShader,
    mixed: GpuShader,
}

/// Blocks to clean, with four in a sample.
pub(crate) struct Numbers<'pictures> {
    pub blocks: &'pictures GpuPicture,
    /// What was taken from all of them, to be added again.
    pub middle: f32,
}

/// The pictures between the steps, for a round of groups.
pub(crate) struct LowRankScratch {
    products: GpuPicture,
    mix: GpuPicture,
}

impl LowRankScratch {
    pub(crate) fn new(work: &mut GpuWork, [columns, rows]: [usize; 2]) -> Self {
        Self {
            products: work.vector_scratch(columns * 2, rows * SIZE),
            mix: work.vector_scratch(columns * 2, rows * MIX_ROWS),
        }
    }
}

impl LowRankShaders {
    pub(crate) fn new(low_rank: LowRank) -> Self {
        Self {
            products: products(low_rank.keeps_mean),
            mix: mix(low_rank),
            weights: GpuShader::new(format!(
                "
fn pixel(at: vec2<i32>) -> f32 {{
    return mix_of(at * vec2(2, {MIX_ROWS}) + vec2(0, {SIZE})).x;
}}
"
            ))
            .vector_source("mix_of"),
            mixed: mixed(),
        }
    }

    /// Cleans the groups in `numbers`. `weights` is how much each group counts.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        scratch: &LowRankScratch,
        numbers: Numbers<'_>,
        limit: f32,
        [cleaned, weights]: [&GpuPicture; 2],
    ) {
        work.run(GpuPass::new(&self.products, &scratch.products).read(numbers.blocks));
        let pass = GpuPass::new(&self.mix, &scratch.mix).read(&scratch.products);
        work.run(pass.number(limit));
        work.run(GpuPass::new(&self.weights, weights).read(&scratch.mix));
        let pass = GpuPass::new(&self.mixed, cleaned).read(numbers.blocks);
        work.run(pass.read(&scratch.mix).number(numbers.middle));
    }
}

/// WGSL that turns eight blocks into their mean and seven differences, times the root of 8, by a
/// Hadamard transform. It does not change the singular values, and is its own opposite but for
/// the factor 1/8.
///
/// Blocks that look alike have nearly the same products, in which floats lose what is small. The
/// differences are small numbers from the start.
const TURNED: &str = "
const SIGNS = mat4x4<f32>(
    1.0, 1.0, 1.0, 1.0,
    1.0, -1.0, 1.0, -1.0,
    1.0, 1.0, -1.0, -1.0,
    1.0, -1.0, -1.0, 1.0
);
struct Halves { low: vec4<f32>, high: vec4<f32> }
fn turned(low: vec4<f32>, high: vec4<f32>) -> Halves {
    return Halves(SIGNS * (low + high), SIGNS * (low - high));
}
";

/// The products of all pairs of turned blocks. A row has those of one with all others, in two
/// samples.
fn products(keeps_mean: bool) -> GpuShader {
    let without_mean = if keeps_mean {
        "blocks.low.x = 0.0;"
    } else {
        ""
    };
    GpuShader::new(format!(
        "{TURNED}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let first = at / vec2(2, {SIZE}) * vec2({SIZE}, {});
    let block = at.y % {SIZE};
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < {SIZE}; y++) {{
        for (var x = 0; x < {SIZE}; x++) {{
            let low = numbers(first + vec2(x, y));
            var blocks = turned(low, numbers(first + vec2(x, y + {SIZE})));
            {without_mean}
            let own = select(blocks.high, blocks.low, block < 4)[block % 4];
            sum += own * select(blocks.high, blocks.low, at.x % 2 == 0);
        }}
    }}
    return sum / 8.0;
}}
",
        2 * SIZE
    ))
    .vector_source("numbers")
}

/// WGSL that turns pairs of rows and columns, as `eigenvectors` does on the CPU: once for each
/// pair. All numbers have a variable of their own, as some drivers are slow with arrays. `m25` is
/// what the matrix has in row 2 and column 5, and in row 5 and column 2 too.
fn turns() -> String {
    use std::fmt::Write;

    let number = |row: usize, column: usize| format!("m{}{}", row.min(column), row.max(column));
    let mut text = String::new();
    for one in 0..SIZE {
        for other in one + 1..SIZE {
            let [first, last, product] =
                [(one, one), (other, other), (one, other)].map(|(row, column)| number(row, column));
            write!(
                text,
                "
        if is_large({product}, {first}, {last}) {{
            is_done = false;
            let turn = turn({product}, {first}, {last});
            {first} -= turn.tangent * {product};
            {last} += turn.tangent * {product};
            {product} = 0.0;
            let part = part{one};
            part{one} = turn.cosine * part - turn.sine * part{other};
            part{other} = turn.sine * part + turn.cosine * part{other};
            let own = own{one};
            own{one} = turn.cosine * own - turn.sine * own{other};
            own{other} = turn.sine * own + turn.cosine * own{other};"
            )
            .expect("a string takes all text");
            for at in (0..SIZE).filter(|&at| at != one && at != other) {
                let (first, last) = (number(one, at), number(other, at));
                write!(
                    text,
                    "
            let old{at} = {first};
            {first} = turn.cosine * old{at} - turn.sine * {last};
            {last} = turn.sine * old{at} + turn.cosine * {last};"
                )
                .expect("a string takes all text");
            }
            text.push_str("\n        }");
        }
    }
    text
}

const TURN: &str = "
struct Turn { cosine: f32, sine: f32, tangent: f32 }

/// Compares with the two values, not with the largest one, which can be a million times as much.
fn is_large(product: f32, first: f32, last: f32) -> bool {
    return abs(product) > max(1e-5 * sqrt(abs(first)) * sqrt(abs(last)), 1e-6);
}

fn turn(product: f32, first: f32, last: f32) -> Turn {
    let slope = (last - first) / (2.0 * product);
    let size = 1.0 / (abs(slope) + sqrt(slope * slope + 1.0));
    let tangent = select(size, -size, slope < 0.0);
    let cosine = 1.0 / sqrt(tangent * tangent + 1.0);
    return Turn(cosine, tangent * cosine, tangent);
}
";

/// Every sample finds all eigenvalues again, as it cannot write more than its own four numbers. Of
/// the vectors it only needs its own row, and the four that its numbers are for.
fn mix(low_rank: LowRank) -> GpuShader {
    use std::fmt::Write;

    let LowRank {
        keeps_mean,
        weighs_groups,
    } = low_rank;
    let (mut read, mut strongest, mut add) = (String::new(), String::new(), String::new());
    for row in 0..SIZE {
        writeln!(
            read,
            "    let low{row} = products(start + vec2(0, {row}));
    let high{row} = products(start + vec2(1, {row}));"
        )
        .expect("a string takes all text");
        for column in row..SIZE {
            let half = if column < 4 { "low" } else { "high" };
            writeln!(
                read,
                "    var m{row}{column} = {half}{row}[{}];",
                column % 4
            )
            .expect("a string takes all text");
        }
        // The vectors start as those of the transform, which turns the result back.
        let ones = |from: usize| {
            let numbers = [0, 1, 2, 3].map(|at| if from + at == row { "1.0" } else { "0.0" });
            format!("vec4({})", numbers.join(", "))
        };
        let (one, other) = (ones(0), ones(4));
        writeln!(
            read,
            "    let sides{row} = turned({one}, {other});
    var part{row} = select(sides{row}.high, sides{row}.low, at.x % 2 == 0);
    var own{row} = select(sides{row}.high, sides{row}.low, row < 4)[row % 4];"
        )
        .expect("a string takes all text");
        writeln!(strongest, "    strongest = max(strongest, m{row}{row});")
            .expect("a string takes all text");
        writeln!(
            add,
            "    let is_first{row} = !KEEPS_MEAN && !has_strongest && m{row}{row} == strongest;
    has_strongest = has_strongest || is_first{row};
    let factor{row} = factor(m{row}{row}, is_first{row});
    made += factor{row} * own{row} * part{row};
    count += f32(factor{row} > 0.0);"
        )
        .expect("a string takes all text");
    }
    GpuShader::new(format!(
        "{TURNED}{TURN}
const KEEPS_MEAN = {keeps_mean};
const WEIGHS_GROUPS = {weighs_groups};

fn factor(value: f32, is_strongest: bool) -> f32 {{
    if is_strongest {{ return 1.0; }}
    if !(value > limit()) {{ return 0.0; }}
    return 0.5 + 0.5 * sqrt(1.0 - limit() / value);
}}

fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let row = at.y % {MIX_ROWS};
    let start = at / vec2(2, {MIX_ROWS}) * vec2(2, {SIZE});
{read}
    for (var sweep = 0; sweep < 6; sweep++) {{
        var is_done = true;{turns}
        if is_done {{ break; }}
    }}
    var strongest = m00;
{strongest}
    var made = vec4<f32>(0.0);
    var count = 0.0;
    // Only one of several equally strong ones is kept, as in black.
    var has_strongest = false;
{add}
    if row < {SIZE} {{ return made / 8.0 + select(0.0, 1.0 / 8.0, KEEPS_MEAN); }}
    return vec4(select(1.0, 1.0 / max(count, 1.0), WEIGHS_GROUPS));
}}
",
        turns = turns()
    ))
    .vector_source("products")
    .number("limit")
}

fn mixed() -> GpuShader {
    GpuShader::new(format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let block = at / vec2({SIZE}, {both});
    let row = at.y % {both};
    let low = numbers(at - vec2(0, row / {SIZE} * {SIZE}));
    let high = numbers(at - vec2(0, row / {SIZE} * {SIZE} - {SIZE}));
    let start = block * vec2(2, {MIX_ROWS}) + vec2(row / {SIZE}, 0);
    var sum = vec4<f32>(middle());
    for (var i = 0; i < 4; i++) {{
        sum += low[i] * mix_of(start + vec2(0, i));
        sum += high[i] * mix_of(start + vec2(0, i + 4));
    }}
    return sum;
}}
",
        both = 2 * SIZE
    ))
    .vector_source("numbers")
    .vector_source("mix_of")
    .number("middle")
}

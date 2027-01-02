//! Layers whose samples come from the 3x3 around them.
//!
//! Done plainly, a sample takes 9 multiplications for each pair of planes. The way here takes
//! 2.25: `F(4x4, 3x3)` of "Fast Algorithms for Convolutional Neural Networks" by Andrew Lavin and
//! Scott Gray, after Shmuel Winograd. A block of 6x6 samples becomes 36 sums, each of which is
//! multiplied by one number, and from those come the 4x4 samples in the middle. The weights go
//! through such a step too.
//!
//! The pictures between the steps have a sample for each block across. Samples that are made
//! together are below each other there: the sums of a block, and the groups of a product.

use std::fmt::Write;

use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::layers;
use super::layers::PictureNeeds;
use super::layers::Pictures;
use super::products::Products;
use crate::network::Layer;

/// Rows and columns that a block makes, and that it reads.
const MADE: usize = 4;
const READ: usize = 6;

/// How many sums there are for a block.
const SUMS: usize = READ * READ;

const WRITING: &str = "text takes everything";

/// The factors of the samples for each sum, in one direction.
const TO_SUMS: [[f32; READ]; READ] = [
    [4.0, 0.0, -5.0, 0.0, 1.0, 0.0],
    [0.0, -4.0, -4.0, 1.0, 1.0, 0.0],
    [0.0, 4.0, -4.0, -1.0, 1.0, 0.0],
    [0.0, -2.0, -1.0, 2.0, 1.0, 0.0],
    [0.0, 2.0, -1.0, -2.0, 1.0, 0.0],
    [0.0, 4.0, 0.0, -5.0, 0.0, 1.0],
];

/// The factors of the sums for each sample.
const TO_SAMPLES: [[f32; READ]; MADE] = [
    [1.0, 1.0, 1.0, 1.0, 1.0, 0.0],
    [0.0, 1.0, -1.0, 2.0, -2.0, 0.0],
    [0.0, 1.0, 1.0, 4.0, 4.0, 0.0],
    [0.0, 1.0, -1.0, 8.0, -8.0, 1.0],
];

/// The factors of the weights for each sum.
const OF_WEIGHTS: &str = "
const FACTORS = array<vec3<f32>, 6>(
    vec3(1.0 / 4.0, 0.0, 0.0),
    vec3(-1.0 / 6.0, -1.0 / 6.0, -1.0 / 6.0),
    vec3(-1.0 / 6.0, 1.0 / 6.0, -1.0 / 6.0),
    vec3(1.0 / 24.0, 1.0 / 12.0, 1.0 / 6.0),
    vec3(1.0 / 24.0, -1.0 / 12.0, 1.0 / 6.0),
    vec3(0.0, 0.0, 1.0),
);
";

/// One shader for each step, in their order.
pub(crate) struct Around {
    weights: GpuShader,
    forward: GpuShader,
    multiply: GpuShader,
    back: GpuShader,
}

/// Makes `line_0` to `line_5`: the sums of row `which` of a table, one for each line of a block.
/// `number` is number `step` of line `LINE`.
fn lines(table: &[[f32; READ]], number: &str) -> String {
    let rows: Vec<_> = table.iter().map(|row| format!("array{row:?}")).collect();
    let rows = rows.join(", ").replace('[', "(").replace(']', ")");
    let (mut starts, mut sums) = (String::new(), String::new());
    for line in 0..READ {
        let number = number.replace("LINE", &line.to_string());
        writeln!(starts, "    var line_{line} = vec4(0.0);").expect(WRITING);
        writeln!(sums, "        line_{line} += factor * {number};").expect(WRITING);
    }
    format!(
        "    var table = array({rows});
{starts}    for (var step = 0; step < {READ}; step++) {{
        let factor = table[which][step];
        if factor == 0.0 {{
            continue;
        }}
{sums}    }}
"
    )
}

/// The list of the sums of all rows of a table, with the numbers of [`lines`].
fn sums(table: &[[f32; READ]]) -> String {
    let sum = |factors: &[f32; READ]| {
        let lines = factors.iter().enumerate();
        let terms = lines.filter(|(_, factor)| **factor != 0.0);
        let terms = terms.map(|(line, factor)| format!("{factor:?} * line_{line}"));
        terms.collect::<Vec<_>>().join(" + ")
    };
    let sums: Vec<_> = table.iter().map(sum).collect();
    format!("array({})", sums.join(", "))
}

/// A row for each sum of each group of the result, with four samples for each group of the source.
fn weights(layer: &Layer) -> GpuShader {
    let text = format!(
        "{weight}{OF_WEIGHTS}
fn pixels(at: vec2<i32>) -> array<vec4<f32>, {READ}> {{
    var factors = FACTORS;
    let group = at.y / {SUMS};
    let down = factors[at.y % {SUMS} / {READ}];
    var columns = array<vec4<f32>, 3>();
    for (var tap = 0; tap < 9; tap++) {{
        let place = (group * 9 + tap) * {fours_in} * 4 + at.x;
        columns[tap % 3] += down[tap / 3] * weight(first(), place);
    }}
    var sums = array<vec4<f32>, {READ}>();
    for (var across = 0; across < {READ}; across++) {{
        let factor = factors[across];
        sums[across] = factor.x * columns[0] + factor.y * columns[1] + factor.z * columns[2];
    }}
    return sums;
}}
",
        weight = layers::weight(),
        fours_in = layer.fours_in,
    );
    let shader = GpuShader::new(text).vector_source("weights");
    shader.number("first").block(1, READ)
}

/// The 36 sums of each block, below each other for each group.
fn forward(layer: &Layer) -> GpuShader {
    let [left, top] = layer.kind.window().before;
    let text = format!(
        "{before}
fn sample(x: i32, y: i32, group: i32) -> vec4<f32> {{
    // Beyond the edges are zeros.
    if x < 0 || x >= source_size().x || y < 0 || y * {fours} >= source_size().y {{
        return vec4(0.0);
    }}
    return before(vec2(x, y * {fours} + group));
}}

fn pixels(at: vec2<i32>) -> array<vec4<f32>, {READ}> {{
    let group = at.y / {SUMS} % {fours};
    let which = at.y % {SUMS} / {READ};
    let x = {MADE} * at.x - {left};
    let y = {MADE} * (at.y / {SUMS} / {fours}) - {top};
{lines}    return {sums};
}}
",
        before = layers::before(layer),
        fours = layer.fours_in,
        lines = lines(&TO_SUMS, "sample(x + step, y + LINE, group)"),
        sums = sums(&TO_SUMS),
    );
    layers::with_before(GpuShader::new(text), layer).block(1, READ)
}

/// Here the groups of a sum are below each other.
fn multiply(layer: &Layer) -> GpuShader {
    let (fours_in, fours_out) = (layer.fours_in, layer.fours_out);
    let begin = format!(
        "    let group = at.y % {fours_out};
    // The sums of a column come first, unlike those of the weights.
    let number = at.y / {fours_out} % {SUMS};
    let sum = number % {READ} * {READ} + number / {READ};
    let first = at.y / {fours_out} / {SUMS} * {fours_in};"
    );
    let factors = format!("weights(vec2(from_group, (group + ROW) * {SUMS} + sum))");
    let products = Products {
        functions: "",
        begin: &begin,
        open: "",
        close: "",
        factors: &factors,
        source: &format!("source(vec2(at.x, (first + from_group) * {SUMS} + number))"),
        end: "SUM",
    };
    let shader = products.shader(layer).matrix_source("weights");
    shader.vector_source("source")
}

/// The samples of the result.
fn back(layer: &Layer) -> GpuShader {
    let fours = layer.fours_out;
    let text = format!(
        "{weight}{after}
fn pixels(at: vec2<i32>) -> array<vec4<f32>, {MADE}> {{
    let group = at.y % {fours};
    let y = at.y / {fours};
    let which = y % {MADE};
    let first = y / {MADE} * {SUMS} * {fours} + group;
    let x = at.x / {MADE};
{lines}    var samples = {sums};
    for (var column = 0; column < {MADE}; column++) {{
        samples[column] = after(at + vec2(column, 0), group, samples[column]);
    }}
    return samples;
}}
",
        weight = layers::weight(),
        after = layers::after(layer),
        lines = lines(
            &TO_SAMPLES,
            &format!("source(vec2(x, first + (LINE * {READ} + step) * {fours}))")
        ),
        sums = sums(&TO_SAMPLES),
    );
    let shader = GpuShader::new(text).vector_source("source");
    layers::with_after(shader, layer).block(MADE, 1)
}

impl Around {
    pub(super) fn new(layer: &Layer) -> Self {
        Self {
            weights: weights(layer),
            forward: forward(layer),
            multiply: multiply(layer),
            back: back(layer),
        }
    }

    pub(super) fn run(&self, work: &mut GpuWork, layer: &Layer, pictures: &Pictures<'_>) {
        let (fours_in, fours_out) = (layer.fours_in, layer.fours_out);
        let made = pictures.size;
        let [columns, rows] = made.map(|side| side.div_ceil(MADE));

        let weights = work.vector_scratch(fours_in * 4, SUMS * fours_out);
        let pass = GpuPass::new(&self.weights, &weights).read(pictures.weights);
        work.run(pass.number(layer.weights as f32));

        let sums = work.vector_scratch(columns, rows * SUMS * fours_in);
        work.run(pictures.before(GpuPass::new(&self.forward, &sums), layer));

        let products = work.vector_scratch(columns, rows * SUMS * fours_out);
        let pass = GpuPass::new(&self.multiply, &products).read(&weights);
        // Four columns of a matrix, and what it is multiplied by.
        work.run(pass.read(&sums).reads_per_sample(5 * fours_in));

        let pass = GpuPass::new(&self.back, pictures.target).read(&products);
        work.run(pictures.after(pass, layer));
    }

    /// The largest picture between the steps has the sums. `made` is the size of the result.
    pub(super) fn needs(layer: &Layer, made: [usize; 2]) -> PictureNeeds {
        let blocks = made.map(|side| side.div_ceil(MADE));
        PictureNeeds::new(blocks, SUMS * layer.fours_in.max(layer.fours_out))
    }
}

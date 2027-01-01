//! Layers whose samples come from the 3x3 around them.
//!
//! Done plainly, a sample takes 9 multiplications for each pair of planes. The way here takes
//! 2.25: `F(4x4, 3x3)` of "Fast Algorithms for Convolutional Neural Networks" by Andrew Lavin and
//! Scott Gray, after Shmuel Winograd. A block of 6x6 samples becomes 36 sums, each of which is
//! multiplied by one number, and from those come the 4x4 samples in the middle. The weights go
//! through such a step too.
//!
//! The pictures between the steps have a sample for each block across, and the 36 sums of a block
//! are below each other.

use std::fmt::Write;

use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::layers;
use super::layers::PictureNeeds;
use super::layers::Pictures;
use crate::network::Layer;

/// Rows and columns that a block makes, and that it reads.
const MADE: usize = 4;
const READ: usize = 6;

/// How many sums there are for a block.
const SUMS: usize = READ * READ;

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
    across: GpuShader,
    down: GpuShader,
    multiply: GpuShader,
    back_down: GpuShader,
    back_across: GpuShader,
}

/// Sets `sum` to that of row `which` of a table. `number` is what to multiply, with `STEP` for the
/// column.
fn sum(table: &[[f32; READ]], number: &str) -> String {
    let mut text = String::from("switch which {\n");
    for (row, factors) in table.iter().enumerate() {
        let mut terms = Vec::new();
        for (step, factor) in factors.iter().enumerate() {
            if *factor != 0.0 {
                let number = number.replace("STEP", &step.to_string());
                terms.push(format!("{factor:?} * {number}"));
            }
        }
        let case = if row + 1 == table.len() {
            "default".to_owned()
        } else {
            format!("case {row}")
        };
        let terms = terms.join(" + ");
        writeln!(text, "        {case}: {{ sum = {terms}; }}").expect("text takes everything");
    }
    text + "    }"
}

/// A row for each sum and group of the result, with four samples for each group of the source.
fn weights(layer: &Layer) -> GpuShader {
    let text = format!(
        "{weight}{OF_WEIGHTS}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var factors = FACTORS;
    let number = at.y / {fours_out};
    let group = at.y % {fours_out};
    let down = factors[number / {READ}];
    let across = factors[number % {READ}];
    var sum = vec4(0.0);
    for (var tap = 0; tap < 9; tap++) {{
        let place = (group * 9 + tap) * {fours_in} * 4 + at.x;
        sum += down[tap / 3] * across[tap % 3] * weight(first(), place);
    }}
    return sum;
}}
",
        weight = layers::weight(),
        fours_in = layer.fours_in,
        fours_out = layer.fours_out,
    );
    let shader = GpuShader::new(text).vector_source("weights");
    shader.number("first")
}

/// The sums of the samples in each row.
fn across(layer: &Layer) -> GpuShader {
    let text = format!(
        "{before}
fn sample(x: i32, row: i32) -> vec4<f32> {{
    // Beyond the edges are zeros.
    if x < 0 || x >= source_size().x {{
        return vec4(0.0);
    }}
    return before(vec2(x, row));
}}

fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours};
    let which = at.y / {fours} % {READ};
    let row = at.y / {fours} / {READ} * {fours} + group;
    let x = {MADE} * at.x - {left};
    var sum = vec4(0.0);
    {sum}
    return sum;
}}
",
        before = layers::before(layer),
        left = layer.kind.window().before[0],
        fours = layer.fours_in,
        sum = sum(&TO_SUMS, "sample(x + STEP, row)"),
    );
    layers::with_before(GpuShader::new(text), layer)
}

/// The sums of those in each column.
fn down(layer: &Layer) -> GpuShader {
    let text = format!(
        "
fn sample(x: i32, y: i32, place: i32) -> vec4<f32> {{
    let row = y * {rows} + place;
    if y < 0 || row >= source_size().y {{
        return vec4(0.0);
    }}
    return source(vec2(x, row));
}}

fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let place = at.y % {rows};
    let which = at.y / {rows} % {READ};
    let y = {MADE} * (at.y / {rows} / {READ}) - {top};
    var sum = vec4(0.0);
    {sum}
    return sum;
}}
",
        rows = READ * layer.fours_in,
        top = layer.kind.window().before[1],
        sum = sum(&TO_SUMS, "sample(at.x, y + STEP, place)"),
    );
    GpuShader::new(text).vector_source("source")
}

fn multiply(layer: &Layer) -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let number = at.y / {fours_out};
    let row = at.y % ({SUMS} * {fours_out});
    var sum = vec4(0.0);
    for (var group = 0; group < {fours_in}; group++) {{
        let factors = mat4x4(
            weights(vec2(group * 4, row)),
            weights(vec2(group * 4 + 1, row)),
            weights(vec2(group * 4 + 2, row)),
            weights(vec2(group * 4 + 3, row)),
        );
        sum += factors * source(vec2(at.x, number * {fours_in} + group));
    }}
    return sum;
}}
",
        fours_in = layer.fours_in,
        fours_out = layer.fours_out,
    );
    let shader = GpuShader::new(text).vector_source("weights");
    shader.vector_source("source")
}

fn back_down(layer: &Layer) -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let place = at.y % {rows};
    let which = at.y / {rows} % {MADE};
    let first = at.y / {rows} / {MADE} * {READ};
    var sum = vec4(0.0);
    {sum}
    return sum;
}}
",
        rows = READ * layer.fours_out,
        sum = sum(
            &TO_SAMPLES,
            &format!(
                "source(vec2(at.x, (first + STEP) * {} + place))",
                READ * layer.fours_out
            ),
        ),
    );
    GpuShader::new(text).vector_source("source")
}

fn back_across(layer: &Layer) -> GpuShader {
    let text = format!(
        "{weight}{after}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours};
    let first = at.y / {fours} * {READ};
    let which = at.x % {MADE};
    let x = at.x / {MADE};
    var sum = vec4(0.0);
    {sum}
    return after(at, group, sum);
}}
",
        weight = layers::weight(),
        after = layers::after(layer),
        fours = layer.fours_out,
        sum = sum(
            &TO_SAMPLES,
            &format!(
                "source(vec2(x, (first + STEP) * {} + group))",
                layer.fours_out
            ),
        ),
    );
    layers::with_after(GpuShader::new(text).vector_source("source"), layer)
}

impl Around {
    pub(super) fn new(layer: &Layer) -> Self {
        Self {
            weights: weights(layer),
            across: across(layer),
            down: down(layer),
            multiply: multiply(layer),
            back_down: back_down(layer),
            back_across: back_across(layer),
        }
    }

    pub(super) fn run(&self, work: &mut GpuWork, layer: &Layer, pictures: &Pictures<'_>) {
        let (fours_in, fours_out) = (layer.fours_in, layer.fours_out);
        let height = pictures.size[1];
        let made = pictures.made_size;
        let [columns, rows] = made.map(|side| side.div_ceil(MADE));

        let weights = work.vector_scratch(fours_in * 4, SUMS * fours_out);
        let pass = GpuPass::new(&self.weights, &weights).read(pictures.weights);
        work.run(pass.number(layer.weights as f32));

        let across = work.vector_scratch(columns, height * READ * fours_in);
        work.run(pictures.before(GpuPass::new(&self.across, &across), layer));

        let sums = work.vector_scratch(columns, rows * SUMS * fours_in);
        work.run(GpuPass::new(&self.down, &sums).read(&across));

        let products = work.vector_scratch(columns, rows * SUMS * fours_out);
        let pass = GpuPass::new(&self.multiply, &products).read(&weights);
        // Four columns of a matrix, and what it is multiplied by.
        work.run(pass.read(&sums).reads_per_sample(5 * fours_in));

        let back = work.vector_scratch(columns, made[1] * READ * fours_out);
        work.run(GpuPass::new(&self.back_down, &back).read(&products));

        let pass = GpuPass::new(&self.back_across, pictures.target).read(&back);
        work.run(pictures.after(pass, layer));
    }

    /// The largest picture between the steps has the sums. `made` is the size of the result.
    pub(super) fn needs(layer: &Layer, made: [usize; 2]) -> PictureNeeds {
        let blocks = made.map(|side| side.div_ceil(MADE));
        PictureNeeds::new(blocks, SUMS * layer.fours_in.max(layer.fours_out))
    }
}

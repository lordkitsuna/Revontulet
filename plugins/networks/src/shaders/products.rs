//! Groups of planes times a matrix. Most layers spend most of their time there.

use std::fmt::Write;

use revontulet_api::GpuShader;

use crate::network::Layer;

/// How many groups of planes are made together, as they are made of the same samples.
const MOST_ROWS: usize = 4;

const WRITING: &str = "text takes everything";

/// The pieces of text of a shader that makes the groups of a sample from those of others.
pub(super) struct Products<'text> {
    /// What the others call.
    pub functions: &'text str,
    /// Sets what the others use.
    pub begin: &'text str,
    /// Opens the loops over all samples that go into one, and sets what depends on those.
    pub open: &'text str,
    /// As many brackets as that opened.
    pub close: &'text str,
    /// The matrix for `from_group` and row `ROW` of the block.
    pub factors: &'text str,
    /// The sample of `from_group`.
    pub source: &'text str,
    /// The result for row `ROW`, whose sum is `SUM`.
    pub end: &'text str,
}

impl Products<'_> {
    pub(super) fn shader(&self, layer: &Layer) -> GpuShader {
        // A block must not reach into the groups of the next sample.
        let rows = (1..=MOST_ROWS).rev();
        let mut rows = rows.filter(|&rows| layer.fours_out.is_multiple_of(rows));
        let rows = rows.next().expect("every number is a multiple of 1");
        let (mut starts, mut sums, mut ends) = (String::new(), String::new(), Vec::new());
        for row in 0..rows {
            let sum = format!("sum_{row}");
            let factors = self.factors.replace("ROW", &row.to_string());
            writeln!(starts, "    var {sum} = vec4(0.0);").expect(WRITING);
            writeln!(sums, "        {sum} += {factors} * numbers;").expect(WRITING);
            let end = self.end.replace("ROW", &row.to_string());
            ends.push(end.replace("SUM", &sum));
        }
        let Self {
            functions,
            begin,
            open,
            close,
            source,
            ..
        } = self;
        let text = format!(
            "{functions}
fn pixels(at: vec2<i32>) -> array<vec4<f32>, {rows}> {{
{begin}
{starts}{open}
    for (var from_group = 0; from_group < {fours_in}; from_group++) {{
        let numbers = {source};
{sums}    }}
{close}
    return array({ends});
}}
",
            fours_in = layer.fours_in,
            ends = ends.join(", "),
        );
        GpuShader::new(text).block(1, rows)
    }
}

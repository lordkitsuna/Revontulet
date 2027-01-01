//! The planes of each sample get the same mean and spread.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::layers;
use crate::network::Form;
use crate::network::Normalize;

pub(crate) struct NormalizeShaders {
    /// The mean of a sample, and what its planes are multiplied by.
    measure: GpuShader,
    change: GpuShader,
    fours: usize,
}

impl NormalizeShaders {
    pub(crate) fn new(normalize: &Normalize, form: Form) -> Self {
        let (fours, planes) = (form.fours(), form.planes());
        let measure = format!(
            "
fn pixel(p: vec2<i32>) -> vec4<f32> {{
    var sum = 0.0;
    for (var group = 0; group < {fours}; group++) {{
        // Planes that are not there are 0.
        sum += dot(source(vec2(p.x, p.y * {fours} + group)), vec4(1.0));
    }}
    let mean = sum / {planes}.0;
    var squares = 0.0;
    for (var group = 0; group < {fours}; group++) {{
        let is_there = 4 * group + vec4(0, 1, 2, 3) < vec4({planes});
        let far = source(vec2(p.x, p.y * {fours} + group)) - mean;
        squares += dot(far, select(vec4(0.0), far, is_there));
    }}
    return vec4(mean, 1.0 / sqrt(squares / {planes}.0 + {least:?}), 0.0, 0.0);
}}
",
            least = normalize.least,
        );
        let bias = match normalize.biases {
            Some(_) => " + weight(biases(), group)",
            None => "",
        };
        let change = format!(
            "{weight}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let group = at.y % {fours};
    let measured = measures(vec2(at.x, at.y / {fours}));
    let made = (source(at) - measured.x) * measured.y;
    return made * weight(factors(), group){bias};
}}
",
            weight = layers::weight(),
        );
        let mut change = GpuShader::new(change)
            .vector_source("source")
            .vector_source("measures")
            .vector_source("weights")
            .number("factors");
        if normalize.biases.is_some() {
            change = change.number("biases");
        }
        Self {
            measure: GpuShader::new(measure).vector_source("source"),
            change,
            fours,
        }
    }

    /// `size` is that of the picture.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        normalize: &Normalize,
        [weights, target]: [&GpuPicture; 2],
        (source, [width, height]): (&GpuPicture, [usize; 2]),
    ) {
        let measures = work.vector_scratch(width, height);
        let pass = GpuPass::new(&self.measure, &measures).read(source);
        work.run(pass.reads_per_sample(2 * self.fours));
        let pass = GpuPass::new(&self.change, target).read(source);
        let pass = pass.read(&measures).read(weights);
        let mut pass = pass.number(normalize.factors as f32);
        if let Some(biases) = normalize.biases {
            pass = pass.number(biases as f32);
        }
        work.run(pass.reads_per_sample(4));
    }
}

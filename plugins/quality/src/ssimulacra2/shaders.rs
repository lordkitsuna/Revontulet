//! The same on the GPU.
//!
//! Means are made by adding up blocks of samples, then blocks of those sums, and so on. As a
//! mean of weighted errors is as good as weighing means, only one sum is needed for all of
//! those, and one more for each fourth power.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::passes;
use crate::passes::CHECKED;
use crate::passes::Pictures;
use crate::passes::Total;

use super::weights;
use super::weights::CONE_BIAS;
use super::weights::CONES;
use super::weights::SCORE;
use super::weights::STABILISER;
use super::weights::ScaleWeights;

const SEE: &str = "
fn root(number: f32) -> f32 {
    return select(pow(number, 1.0 / 3.0), 0.0, number <= 0.0);
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    let light = source(at).xyz;
    let long = root(dot(LONG, light) + BIAS) - BIAS_ROOT;
    let medium = root(dot(MEDIUM, light) + BIAS) - BIAS_ROOT;
    let short = root(dot(SHORT, light) + BIAS) - BIAS_ROOT;
    let brightness = 0.5 * (long + medium);
    let red_green = 0.5 * (long - medium) * 14.0 + 0.42;
    return vec4(red_green, brightness + 0.01, short - brightness + 0.55, 0.0);
}
";

/// The errors of X, Y and B at one place.
const ERRORS: &str = "
struct Errors {
    structure: vec3<f32>,
    added: vec3<f32>,
    lost: vec3<f32>,
}

fn errors(at: vec2<i32>) -> Errors {
    let mean = means(at).xyz;
    let original_mean = original_means(at).xyz;
    let difference = mean - original_mean;
    let both = 2.0 * (products(at).xyz - mean * original_mean) + STABILISER;
    let square = difference * difference;
    let apart = differences(at).xyz - square;
    let structure = (apart + square * both) / (both + apart);
    let edge = abs(own(at).xyz - mean);
    let original_edge = abs(original(at).xyz - original_mean);
    // The same as the quotient of both plus 1, minus 1, but exact for small ones.
    let change = (edge - original_edge) / (1.0 + original_edge);
    let none = vec3(0.0);
    return Errors(max(structure, none), max(change, none), max(-change, none));
}

fn fourth(number: vec3<f32>) -> vec3<f32> {
    let square = number * number;
    return square * square;
}
";

pub(super) struct Shaders {
    pictures: Pictures,
    see: GpuShader,
    /// Blurring across, of a picture, of the squared difference of two, and of their product.
    across: [GpuShader; 3],
    down: GpuShader,
    scales: Vec<ScaleShaders>,
    score: GpuShader,
}

struct ScaleShaders {
    /// Each adds up some of the errors.
    errors: [Total; 3],
    /// All weighted errors of the scale, from their sums.
    weigh: GpuShader,
}

fn vector(numbers: [f64; 3]) -> String {
    let [x, y, b] = numbers.map(|number| number as f32);
    format!("vec3({x:?}, {y:?}, {b:?})")
}

fn see() -> GpuShader {
    let [long, medium, short] = CONES.map(|cone| vector(cone.map(f64::from)));
    GpuShader::new(format!(
        "const LONG = {long};\nconst MEDIUM = {medium};\nconst SHORT = {short};\n\
         const BIAS = {CONE_BIAS:?};\nconst BIAS_ROOT = {:?};\n{SEE}",
        CONE_BIAS.cbrt()
    ))
    .vector_source("source")
}

impl ScaleShaders {
    fn new(weights: &ScaleWeights) -> Self {
        let [structure, added, lost] = weights.means.map(vector);
        let mean = format!(
            "dot(found.structure, {structure}) + dot(found.added, {added}) + \
             dot(found.lost, {lost})"
        );
        let errors = [
            format!("vec4(fourth(found.structure), {mean})"),
            "vec4(fourth(found.added), 0.0)".to_owned(),
            "vec4(fourth(found.lost), 0.0)".to_owned(),
        ];
        let errors = errors.map(|value| {
            let text = format!(
                "const STABILISER = {STABILISER:?};\n{ERRORS}\n\
                 fn value(at: vec2<i32>) -> vec4<f32> {{\n\
                     let found = errors(at);\n    return {value};\n}}\n"
            );
            let sources = [
                "own",
                "original",
                "means",
                "original_means",
                "differences",
                "products",
            ];
            Total::new("one + other", &text, &sources)
        });
        let [structure, added, lost] = weights.fourths.map(vector);
        let weigh = GpuShader::new(format!(
            "
fn root(sum: vec3<f32>) -> vec3<f32> {{ return sqrt(sqrt(sum / count())); }}

fn pixel(at: vec2<i32>) -> f32 {{
    let first = structure(at);
    return first.w / count() + dot(root(first.xyz), {structure})
        + dot(root(added(at).xyz), {added}) + dot(root(lost(at).xyz), {lost});
}}
"
        ));
        let weigh = weigh.vector_source("structure").vector_source("added");
        Self {
            errors,
            weigh: weigh.vector_source("lost").number("count"),
        }
    }
}

impl Shaders {
    /// `count` is how many sizes there are.
    pub(super) fn new(count: usize) -> Self {
        let blur = weights::blur();
        let both = |value: &str| {
            let shader = GpuShader::new(blur.shader(value, "vec2(1, 0)"));
            shader.vector_source("source").vector_source("original")
        };
        let [scale, first, second, third, exponent] = SCORE.map(|number| number as f32);
        let mut score = format!(
            "
{CHECKED}
fn pixel(at: vec2<i32>) -> f32 {{
    let scaled = (SUM) * {scale:?};
    let curved = scaled * ({first:?} + scaled * ({second:?} + scaled * {third:?}));
    let lost = 10.0 * pow(max(curved, 1e-30), {exponent:?});
    return checked(select(100.0, 100.0 - lost, curved > 0.0));
}}
"
        );
        let names: Vec<String> = (0..count).map(|scale| format!("scale{scale}")).collect();
        let sum: Vec<String> = names.iter().map(|name| format!("{name}(at)")).collect();
        score = score.replace("SUM", &sum.join(" + "));
        let score = names
            .iter()
            .fold(GpuShader::new(score), |shader, name| shader.source(name))
            .vector_source("unusable");
        Self {
            pictures: Pictures::new(),
            see: see(),
            across: [
                GpuShader::new(blur.shader("source(at)", "vec2(1, 0)")).vector_source("source"),
                both("(source(at) - original(at)) * (source(at) - original(at))"),
                both("source(at) * original(at)"),
            ],
            down: GpuShader::new(blur.shader("source(at)", "vec2(0, 1)")).vector_source("source"),
            scales: (0..count)
                .map(|scale| ScaleShaders::new(&ScaleWeights::new(scale, count)))
                .collect(),
            score,
        }
    }

    /// Adds the passes that compare two frames of RGB, and writes the score as the output's only
    /// sample. `sizes` are those of the pictures to compare, from the largest.
    pub(super) fn run(&self, work: &mut GpuWork, frames: [&GpuFrame; 2], sizes: &[[usize; 2]]) {
        let mut pictures = self.pictures.read(work, frames, sizes[0]);
        let unusable = self.pictures.unusable(work, &pictures, sizes[0]);
        let mut found = Vec::with_capacity(sizes.len());
        for (scale, &size) in sizes.iter().enumerate() {
            if scale > 0 {
                pictures = self.pictures.halved(work, &pictures, size);
            }
            found.push(self.weighted_errors(work, &pictures, size, &self.scales[scale]));
        }
        let pass = GpuPass::new(&self.score, &GpuWork::output(0));
        work.run(found.iter().fold(pass, GpuPass::read).read(&unusable));
    }

    fn weighted_errors(
        &self,
        work: &mut GpuWork,
        pictures: &[GpuPicture; 2],
        size: [usize; 2],
        shaders: &ScaleShaders,
    ) -> GpuPicture {
        let [own, original] = pictures
            .each_ref()
            .map(|picture| passes::run(work, &self.see, size, &[picture]));
        let [plain, differences, products] = &self.across;
        let blurred = [
            (plain, vec![&own]),
            (plain, vec![&original]),
            (differences, vec![&own, &original]),
            (products, vec![&own, &original]),
        ];
        let blurred = blurred.map(|(across, sources)| {
            let across = passes::run(work, across, size, &sources);
            passes::run(work, &self.down, size, &[&across])
        });
        let [means, original_means, differences, products] = &blurred;
        let sources = [
            &own,
            &original,
            means,
            original_means,
            differences,
            products,
        ];
        let sums = shaders
            .errors
            .each_ref()
            .map(|total| total.run(work, size, &sources));
        let weighted = work.scratch(1, 1);
        let pass = GpuPass::new(&shaders.weigh, &weighted);
        let pass = sums.iter().fold(pass, GpuPass::read);
        work.run(pass.number((size[0] * size[1]) as f32));
        weighted
    }
}

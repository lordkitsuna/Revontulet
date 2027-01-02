//! Running a layer on the GPU.

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use super::around::Around;
use super::direct;
use crate::network::Bend;
use crate::network::FOUR;
use crate::network::Layer;
use crate::store;

/// The shaders of a layer. Layers of the same form have equal ones, which are only compiled
/// once: where their weights are is a number.
pub(crate) enum LayerShaders {
    Around(Around),
    /// For all others.
    Direct(GpuShader),
}

/// `weight(number, place)` is one that many fours after `number`.
pub(super) fn weight() -> String {
    format!(
        "
fn weight(first: f32, place: i32) -> vec4<f32> {{
    let at = i32(first) + place;
    return weights(vec2(at % {fours}, at / {fours}));
}}
",
        fours = store::FOURS,
    )
}

/// `before(at)` is a sample of the source, with what is added to it before.
pub(super) fn before(layer: &Layer) -> &'static str {
    if layer.added_before.is_some() {
        "fn before(at: vec2<i32>) -> vec4<f32> { return source(at) + added_before(at); }\n"
    } else {
        "fn before(at: vec2<i32>) -> vec4<f32> { return source(at); }\n"
    }
}

/// `after(at, group, sum)` is a sample of the result.
pub(super) fn after(layer: &Layer) -> String {
    let mut text =
        String::from("fn after(at: vec2<i32>, group: i32, sum: vec4<f32>) -> vec4<f32> {\n");
    text += "    var made = sum;\n";
    if layer.biases.is_some() {
        text += "    made += weight(biases(), group);\n";
    }
    if layer.added_after.is_some() {
        text += "    made += added_after(at);\n";
    }
    text += &bent(layer.bend);
    text + "    return made;\n}\n"
}

/// Bends the numbers in `made`, which are of `group`. [`Bend::Slopes`] needs [`weight`], and
/// `slopes()` for where they begin.
pub(super) fn bent(bend: Bend) -> String {
    let leaking = |slope: &str| {
        format!("    made = max(made, vec4(0.0)) + {slope} * min(made, vec4(0.0));\n")
    };
    match bend {
        Bend::Straight => String::new(),
        Bend::Limited => "    made = max(made, vec4(0.0));\n".to_owned(),
        Bend::Smooth => "    made = made / (1.0 + exp(-made));\n".to_owned(),
        Bend::Leaking(slope) => leaking(&format!("({slope:?})")),
        Bend::Slopes(_) => leaking("weight(slopes(), group)"),
        Bend::Bulged => "    {
        let far = abs(made);
        let t = 1.0 / (1.0 + 0.2316419 * far);
        let inner = 0.7107069 + t * (-0.726576 + t * 0.5307027);
        let tail = t * (0.1274148 + t * (-0.14224837 + t * inner)) * exp(-0.5 * made * made);
        made = max(made, vec4(0.0)) - far * tail;
    }
"
        .to_owned(),
        Bend::Share => "    made = 1.0 / (1.0 + exp(-made));\n".to_owned(),
        Bend::Within(least, most) => {
            format!("    made = min(max(made, vec4({least:?})), vec4({most:?}));\n")
        }
    }
}

/// Declares what [`before`] needs.
pub(super) fn with_before(shader: GpuShader, layer: &Layer) -> GpuShader {
    let shader = shader.vector_source("source");
    match layer.added_before {
        Some(_) => shader.vector_source("added_before"),
        None => shader,
    }
}

/// Declares what [`after`] and [`weight`] need.
pub(super) fn with_after(shader: GpuShader, layer: &Layer) -> GpuShader {
    let mut shader = shader.vector_source("weights");
    if layer.added_after.is_some() {
        shader = shader.vector_source("added_after");
    }
    if layer.biases.is_some() {
        shader = shader.number("biases");
    }
    if matches!(layer.bend, Bend::Slopes(_)) {
        shader = shader.number("slopes");
    }
    shader
}

/// The pictures that a layer works with.
pub(crate) struct Pictures<'pictures> {
    pub weights: &'pictures GpuPicture,
    /// All so far, by their numbers.
    pub made: &'pictures [GpuPicture],
    pub target: &'pictures GpuPicture,
    /// Samples in a row and rows of the result.
    pub size: [usize; 2],
}

impl Pictures<'_> {
    /// Gives a pass what [`with_before`] declares.
    pub(super) fn before(&self, pass: GpuPass, layer: &Layer) -> GpuPass {
        let pass = pass.read(&self.made[layer.source]);
        match layer.added_before {
            Some(added) => pass.read(&self.made[added]),
            None => pass,
        }
    }

    /// Gives a pass what [`with_after`] declares.
    pub(super) fn after(&self, pass: GpuPass, layer: &Layer) -> GpuPass {
        let mut pass = pass.read(self.weights);
        if let Some(added) = layer.added_after {
            pass = pass.read(&self.made[added]);
        }
        if let Some(biases) = layer.biases {
            pass = pass.number(biases as f32);
        }
        if let Bend::Slopes(start) = layer.bend {
            pass = pass.number(start as f32);
        }
        pass
    }
}

impl LayerShaders {
    pub(crate) fn new(layer: &Layer) -> Self {
        if layer.kind.is_around() {
            Self::Around(Around::new(layer))
        } else {
            Self::Direct(direct::shader(layer))
        }
    }

    pub(crate) fn run(&self, work: &mut GpuWork, layer: &Layer, pictures: &Pictures<'_>) {
        match self {
            Self::Around(around) => around.run(work, layer, pictures),
            Self::Direct(shader) => {
                let pass = GpuPass::new(shader, pictures.target);
                let pass = pictures.after(pictures.before(pass, layer), layer);
                // Four columns of a matrix, and what it is multiplied by.
                let reads = 5 * direct::taps(layer.kind) * layer.fours_in;
                let pass = pass.read(pictures.weights).number(layer.weights as f32);
                work.run(pass.reads_per_sample(reads));
            }
        }
    }

    /// What the pictures within a layer need that makes one of `size`.
    pub(crate) fn needs(layer: &Layer, size: [usize; 2]) -> PictureNeeds {
        if layer.kind.is_around() {
            Around::needs(layer, size)
        } else {
            PictureNeeds::default()
        }
    }
}

/// What the largest pictures take. A GPU limits both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PictureNeeds {
    pub bytes: usize,
    pub rows: usize,
}

impl PictureNeeds {
    /// Of a picture with `fours` groups of planes.
    pub(crate) fn new([width, height]: [usize; 2], fours: usize) -> Self {
        let rows = height.saturating_mul(fours);
        let samples = rows.saturating_mul(width);
        Self {
            bytes: samples.saturating_mul(FOUR * size_of::<f32>()),
            rows,
        }
    }

    pub(crate) fn max(self, other: Self) -> Self {
        Self {
            bytes: self.bytes.max(other.bytes),
            rows: self.rows.max(other.rows),
        }
    }
}

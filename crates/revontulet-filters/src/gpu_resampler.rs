//! The same as `resampler` and `plane_rows`, as shaders.

use std::sync::Arc;

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::SampleFormat;

use crate::plane_rows::Coding;
use crate::resampler::PlaneWeights;
use crate::resampler::Weights;

/// Reads a sample by its meaning, and writes one.
const CODING: &str = "
fn meaning(at: vec2<i32>) -> f32 {
    return (stored(at) - read_offset()) * read_factor();
}

fn to_store(value: f32, at: vec2<i32>) -> f32 {
    return value * write_span() + write_offset() + dither((at.y & 7) * 8 + (at.x & 7));
}
";

const COPY: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    return to_store(meaning(at), at);
}
";

const RESAMPLE: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let entry = place(at) * (TAPS + 1);
    let first = i32(weights(entry));
    var sum = 0.0;
    for (var tap = 0; tap < TAPS; tap++) {
        sum += meaning(input(at, first + tap)) * weights(entry + 1 + tap);
    }
    return to_store(sum, at);
}
";

const ACROSS: &str = "
fn place(at: vec2<i32>) -> i32 { return at.x; }
fn input(at: vec2<i32>, sample: i32) -> vec2<i32> { return vec2(sample, at.y); }
";

const DOWN: &str = "
fn place(at: vec2<i32>) -> i32 { return at.y; }
fn input(at: vec2<i32>, sample: i32) -> vec2<i32> { return vec2(at.x, sample); }
";

/// A plane to read.
#[derive(Clone, Copy)]
pub(crate) struct GpuPlane<'work> {
    pub picture: &'work GpuPicture,
    /// Which of its four floats, if each sample has four.
    pub component: Option<usize>,
    pub coding: Coding,
}

/// A plane to write.
#[derive(Clone, Copy)]
pub(crate) struct GpuTarget<'work> {
    pub picture: &'work GpuPicture,
    pub coding: Coding,
    /// What to add to the samples of each square of 8x8, row by row.
    pub dither: &'work Arc<[f32]>,
}

/// [`Weights`] as shaders read them.
struct Table {
    taps: usize,
    values: Arc<[f32]>,
}

/// The weights for a plane, for both the CPU and the GPU.
pub(crate) struct Scale {
    pub weights: PlaneWeights,
    pub gpu: GpuWeights,
}

/// [`PlaneWeights`] as shaders read them.
pub(crate) struct GpuWeights {
    /// `None` if nothing changes in this direction.
    across: Option<Table>,
    down: Option<Table>,
    /// The size of the picture between the two passes.
    between: (usize, usize),
    /// Columns are scaled before rows if that keeps this picture smaller.
    is_down_first: bool,
}

impl From<PlaneWeights> for Scale {
    fn from(weights: PlaneWeights) -> Self {
        Self {
            gpu: GpuWeights::new(&weights),
            weights,
        }
    }
}

impl GpuWeights {
    pub(crate) fn new(weights: &PlaneWeights) -> Self {
        let PlaneWeights { across, down } = weights;
        let down_first = (across.input_count(), down.output_count());
        let across_first = (across.output_count(), down.input_count());
        let is_down_first = down_first.0 * down_first.1 < across_first.0 * across_first.1;
        Self {
            across: table(across),
            down: table(down),
            between: if is_down_first {
                down_first
            } else {
                across_first
            },
            is_down_first,
        }
    }
}

fn table(weights: &Weights) -> Option<Table> {
    (!weights.is_identity()).then(|| Table {
        taps: weights.taps(),
        values: weights.table(),
    })
}

/// No dithering, for a [`GpuTarget`].
pub(crate) fn plain_rounding() -> Arc<[f32]> {
    Arc::from([0.0; 64])
}

/// Adds the passes that resample `source` into `target`.
pub(crate) fn resample(
    work: &mut GpuWork,
    source: GpuPlane<'_>,
    weights: &GpuWeights,
    target: GpuTarget<'_>,
) {
    let across = weights.across.as_ref().map(|table| (ACROSS, table));
    let down = weights.down.as_ref().map(|table| (DOWN, table));
    let (first, second) = if weights.is_down_first {
        (down, across)
    } else {
        (across, down)
    };
    match (first, second) {
        (None, None) => work.run(pass(source, None, target)),
        (Some(only), None) | (None, Some(only)) => work.run(pass(source, Some(only), target)),
        (Some(first), Some(second)) => {
            let (width, height) = weights.between;
            let between = work.scratch(width, height);
            let coding = Coding::plain(SampleFormat::F32);
            let dither = plain_rounding();
            let halfway = GpuTarget {
                picture: &between,
                coding,
                dither: &dither,
            };
            work.run(pass(source, Some(first), halfway));
            let source = GpuPlane {
                picture: &between,
                component: None,
                coding,
            };
            work.run(pass(source, Some(second), target));
        }
    }
}

/// One pass, which resamples in the direction of the text in `weights` if there
/// is any.
fn pass(source: GpuPlane<'_>, weights: Option<(&str, &Table)>, target: GpuTarget<'_>) -> GpuPass {
    let stored = match source.component {
        None => "source(at)".to_owned(),
        Some(component) => format!("source(at)[{component}]"),
    };
    let mut text = format!("{CODING}\nfn stored(at: vec2<i32>) -> f32 {{ return {stored}; }}\n");
    match weights {
        None => text.push_str(COPY),
        Some((direction, table)) => {
            text.push_str(&format!("const TAPS = {};\n", table.taps));
            text.push_str(direction);
            text.push_str(RESAMPLE);
        }
    }
    let shader = GpuShader::new(text);
    let shader = match source.component {
        None => shader.source("source"),
        Some(_) => shader.vector_source("source"),
    };
    let mut shader = shader
        .number("read_offset")
        .number("read_factor")
        .number("write_offset")
        .number("write_span")
        .table("dither");
    if weights.is_some() {
        shader = shader.table("weights");
    }
    let pass = GpuPass::new(&shader, target.picture)
        .read(source.picture)
        .number(source.coding.offset())
        .number(1.0 / source.coding.span())
        .number(target.coding.offset())
        .number(target.coding.span())
        .table(target.dither);
    match weights {
        None => pass,
        Some((_, table)) => pass.table(&table.values),
    }
}

/// Adds a pass that fills `target` with the number for 0.
pub(crate) fn fill(work: &mut GpuWork, target: GpuTarget<'_>) {
    let text = "
fn pixel(at: vec2<i32>) -> f32 {
    return write_offset() + dither((at.y & 7) * 8 + (at.x & 7));
}
";
    let shader = GpuShader::new(text).number("write_offset").table("dither");
    work.run(
        GpuPass::new(&shader, target.picture)
            .number(target.coding.offset())
            .table(target.dither),
    );
}

//! Steps on the GPU that several measures take.
//!
//! [`Pictures`] have their three planes in the first three numbers of each sample. When they are
//! read, the fourth is 1 if one of these cannot be used, and else 0. [`Total`] is for all pictures.

use revontulet_api::GpuFrame;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;

use crate::compared::LARGEST_SAMPLE;

/// How many samples along each side are put together at once.
const BLOCK: usize = 8;

/// Looks at the bits, as shaders need not know numbers that are infinite or none.
const PACK: &str = "
fn is_unusable(sample: f32) -> bool {
    return (bitcast<u32>(sample) & 0x7fffffffu) > bitcast<u32>(LARGEST_SAMPLE);
}

fn pixel(at: vec2<i32>) -> vec4<f32> {
    let samples = vec3(red(at), green(at), blue(at));
    let unusable = is_unusable(samples.x) || is_unusable(samples.y) || is_unusable(samples.z);
    return vec4(samples, f32(unusable));
}
";

/// For the shaders that write results. The first sample of `unusable` comes from
/// [`Pictures::unusable`].
pub(crate) const CHECKED: &str = "
fn checked(result: f32) -> f32 {
    let is_unusable = u32(unusable(vec2(0)).x > 0.0);
    // No number, or the result.
    return bitcast<f32>(select(bitcast<u32>(result), is_unusable * 0x7fc00000u, is_unusable > 0));
}
";

const HALVE: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let first = 2 * at;
    let above = source(first) + source(first + vec2(1, 0));
    return 0.25 * (above + source(first + vec2(0, 1)) + source(first + vec2(1, 1)));
}
";

/// Puts a block together. `value` is what each sample gives, and `joined` puts two together.
const JOIN: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    let first = at * BLOCK;
    let end = min(first + BLOCK, extent());
    var all_together = vec4(0.0);
    for (var y = first.y; y < end.y; y++) {
        for (var x = first.x; x < end.x; x++) {
            all_together = joined(all_together, value(vec2(x, y)));
        }
    }
    return all_together;
}
";

/// Adds a pass and returns what it writes.
pub(crate) fn run(
    work: &mut GpuWork,
    shader: &GpuShader,
    [width, height]: [usize; 2],
    sources: &[&GpuPicture],
) -> GpuPicture {
    let target = work.vector_scratch(width, height);
    let pass = GpuPass::new(shader, &target);
    work.run(sources.iter().fold(pass, |pass, source| pass.read(source)));
    target
}

/// Reads frames of RGB, and makes pictures half as large.
pub(crate) struct Pictures {
    pack: GpuShader,
    halve: GpuShader,
    unusable: Total,
}

impl Pictures {
    pub(crate) fn new() -> Self {
        let pack = format!("const LARGEST_SAMPLE = {LARGEST_SAMPLE:?};\n{PACK}");
        let pack = GpuShader::new(pack).source("red").source("green");
        Self {
            pack: pack.source("blue"),
            halve: GpuShader::new(HALVE).vector_source("source"),
            unusable: Total::new(
                "max(one, other)",
                "fn value(at: vec2<i32>) -> vec4<f32> {
                    return vec4(max(own(at).w, original(at).w));
                }",
                &["own", "original"],
            ),
        }
    }

    pub(crate) fn read(
        &self,
        work: &mut GpuWork,
        frames: [&GpuFrame; 2],
        size: [usize; 2],
    ) -> [GpuPicture; 2] {
        frames.map(|frame| {
            let planes = [0, 1, 2].map(|plane| frame.plane(plane));
            run(work, &self.pack, size, &planes.each_ref())
        })
    }

    /// A picture of one sample, which is above 0 if one of two pictures cannot be compared.
    /// They have to come from [`read`](Self::read). `size` is theirs.
    pub(crate) fn unusable(
        &self,
        work: &mut GpuWork,
        pictures: &[GpuPicture; 2],
        size: [usize; 2],
    ) -> GpuPicture {
        self.unusable.run(work, size, &pictures.each_ref())
    }

    /// `size` is that of the result.
    pub(crate) fn halved(
        &self,
        work: &mut GpuWork,
        pictures: &[GpuPicture; 2],
        size: [usize; 2],
    ) -> [GpuPicture; 2] {
        pictures
            .each_ref()
            .map(|picture| run(work, &self.halve, size, &[picture]))
    }
}

/// Puts all samples of a picture together as one, starting with zeros.
pub(crate) struct Total {
    first: GpuShader,
    next: GpuShader,
}

impl Total {
    /// `joined` puts `one` and `other` together. `text` has `fn value(at)`, for the samples of
    /// the first of `sources`.
    pub(crate) fn new(joined: &str, text: &str, sources: &[&str]) -> Self {
        let shader = |text: &str, sources: &[&str]| {
            let extent = sources[0];
            let text = format!(
                "const BLOCK = {BLOCK};\n\
                 fn extent() -> vec2<i32> {{ return {extent}_size(); }}\n\
                 fn joined(one: vec4<f32>, other: vec4<f32>) -> vec4<f32> {{ return {joined}; }}\n\
                 {text}\n{JOIN}"
            );
            let shader = GpuShader::new(text);
            sources
                .iter()
                .fold(shader, |shader, name| shader.vector_source(name))
        };
        Self {
            first: shader(text, sources),
            next: shader(
                "fn value(at: vec2<i32>) -> vec4<f32> { return source(at); }",
                &["source"],
            ),
        }
    }

    /// The result has one sample. `size` is that of the sources.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        size: [usize; 2],
        sources: &[&GpuPicture],
    ) -> GpuPicture {
        let mut size = size.map(|side| side.div_ceil(BLOCK));
        let mut total = run(work, &self.first, size, sources);
        while size != [1, 1] {
            size = size.map(|side| side.div_ceil(BLOCK));
            total = run(work, &self.next, size, &[&total]);
        }
        total
    }
}

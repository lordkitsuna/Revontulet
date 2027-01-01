//! The same arithmetic as in `band`, as shaders.
//!
//! Neighbouring samples share most of their patches, so the sum over a patch is
//! made in two passes: first across, then down. The first keeps its sums in
//! pictures of four floats, for four shifts at a time.

use std::sync::Arc;

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;

use crate::NlMeansSettings;
use crate::NlMeansWeighting;
use crate::band;

/// How many shifts one picture has room for.
const PER_PICTURE: usize = 4;

/// How many of these pictures are summed together. `DOWN` has one source for
/// each.
const PICTURES: usize = 2;

const SHIFTS: usize = PER_PICTURE * PICTURES;

/// What both comparing shaders need.
const COMMON: &str = "
/// Keeps infinity and what is not a number out of the sums, where they would
/// spread even at weight 0. No patch is like one with this value.
fn finite(sample: f32) -> f32 {
    let is_finite = (bitcast<u32>(sample) & 0x7f800000u) != 0x7f800000u;
    return select(1e15, sample, is_finite);
}

fn shift(number: i32) -> vec2<i32> {
    return vec2(i32(shifts(2 * number)), i32(shifts(2 * number + 1)));
}

/// The samples of the other frame at four shifts.
fn others(at: vec2<i32>, first: i32) -> vec4<f32> {
    return vec4(
        finite(other(at + shift(first))),
        finite(other(at + shift(first + 1))),
        finite(other(at + shift(first + 2))),
        finite(other(at + shift(first + 3))),
    );
}
";

/// The squared differences, summed across a patch. Row 0 is `PATCH` rows above
/// the picture.
const ACROSS: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    var sums = vec4(0.0);
    for (var x = -PATCH; x <= PATCH; x++) {
        let place = at + vec2(x, -PATCH);
        let steps = current(place) - others(place, i32(first()));
        sums += steps * steps;
    }
    return sums;
}
";

/// Sums the results of `ACROSS` down a patch, and adds the samples they belong
/// to: x is the weighted sum, y the weights, z the largest weight.
const DOWN: &str = "
fn pixel(at: vec2<i32>) -> vec4<f32> {
    var low = vec4(0.0);
    var high = vec4(0.0);
    for (var y = 0; y <= 2 * PATCH; y++) {
        low += low_sums(at + vec2(0, y));
        high += high_sums(at + vec2(0, y));
    }
    var sums = START;
    add(&sums, low, others(at, 0), 0.0);
    add(&sums, high, others(at, 4), 4.0);
    return sums;
}

fn add(sums: ptr<function, vec4<f32>>, differences: vec4<f32>, samples: vec4<f32>, first: f32) {
    // From 1 for equal patches down to 0. The comparison is also false for what
    // is not a number.
    let likeness = LIKENESS;
    let is_used = vec4(0.0, 1.0, 2.0, 3.0) + first < vec4(count());
    // In the guide, the patch around a sample that `finite` replaced may be like
    // the other.
    let counts = (likeness > vec4(0.0)) & is_used & (samples < vec4(1e15));
    let weights = select(vec4(0.0), WEIGHT, counts);
    let largest = max(max(weights.x, weights.y), max(weights.z, weights.w));
    let before = *sums;
    *sums = vec4(
        before.x + dot(weights, samples),
        before.y + dot(weights, vec4(1.0)),
        max(before.z, largest),
        0.0,
    );
}
";

/// Adds each sample itself, weighed like the one most alike, and divides.
const FINISH: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let sums = sums(at);
    let sample = current(at);
    let own = max(sums.z, LEAST);
    if own > 0.0 {
        return (sums.x + own * sample) / (sums.y + own);
    }
    return sample;
}
";

const COPY: &str = "fn pixel(at: vec2<i32>) -> f32 { return current(at); }";

pub(crate) struct Shaders {
    patch: usize,
    across: GpuShader,
    /// The first pass that adds to the sums.
    down_first: GpuShader,
    down: GpuShader,
    finish: GpuShader,
    copy: GpuShader,
    /// All shifts for the frame being denoised: without no shift at all.
    shifts_in_current: Vec<Shifts>,
    /// The same for any other frame.
    shifts_in_other: Vec<Shifts>,
}

/// A plane of a frame.
pub(crate) struct Plane {
    pub samples: GpuPicture,
    /// Where patches are compared: the plane itself, or that of the guide.
    pub patches: GpuPicture,
}

/// Up to [`SHIFTS`] shifts that are worked on together.
struct Shifts {
    count: usize,
    /// Across and down for each, filled up with zeros.
    table: Arc<[f32]>,
}

impl Shaders {
    pub(crate) fn new(settings: &NlMeansSettings) -> Self {
        let patch = settings.patch_radius;
        let compare = |text: &str| {
            GpuShader::new(format!("const PATCH = {patch};\n{COMMON}{text}")).table("shifts")
        };
        let (likeness, weight) = match settings.weights {
            NlMeansWeighting::Compact => ("1.0 - differences * scale()", "likeness * likeness"),
            NlMeansWeighting::Gaussian => ("exp(-differences * scale())", "likeness"),
        };
        let least = format!("{:e}", band::least_own_weight(settings.weights));
        let down = |start: &str| {
            let text = DOWN.replace("START", start).replace("LIKENESS", likeness);
            compare(&text.replace("WEIGHT", weight))
                .source("other")
                .vector_source("low_sums")
                .vector_source("high_sums")
                .number("scale")
                .number("count")
        };
        Self {
            patch,
            across: compare(ACROSS)
                .source("current")
                .source("other")
                .number("first"),
            down_first: down("vec4(0.0)"),
            down: down("before(at)").vector_source("before"),
            finish: GpuShader::new(FINISH.replace("LEAST", &least))
                .source("current")
                .vector_source("sums"),
            copy: GpuShader::new(COPY).source("current"),
            shifts_in_current: shifts(settings.search_radius, true),
            shifts_in_other: shifts(settings.search_radius, false),
        }
    }

    /// Leaves a plane as it is.
    pub(crate) fn copy(&self, work: &mut GpuWork, current: &GpuPicture, output: &GpuPicture) {
        work.run(GpuPass::new(&self.copy, output).read(current));
    }

    /// Denoises a plane of `size`. `scale` is as in `Band`.
    pub(crate) fn denoise(
        &self,
        work: &mut GpuWork,
        current: &Plane,
        others: &[Plane],
        output: &GpuPicture,
        size: PlaneSize,
        scale: f32,
    ) {
        let mut across = Vec::with_capacity(PICTURES);
        for _ in 0..PICTURES {
            across.push(work.vector_scratch(size.width, size.height + 2 * self.patch));
        }
        let mut sums: Option<GpuPicture> = None;
        let mut spare = work.vector_scratch(size.width, size.height);
        let in_current = self
            .shifts_in_current
            .iter()
            .map(|shifts| (current, shifts));
        let in_others = others.iter().flat_map(|other| {
            self.shifts_in_other
                .iter()
                .map(move |shifts| (other, shifts))
        });
        for (other, shifts) in in_current.chain(in_others) {
            for (number, across) in across.iter().enumerate() {
                work.run(
                    GpuPass::new(&self.across, across)
                        .read(&current.patches)
                        .read(&other.patches)
                        .number((PER_PICTURE * number) as f32)
                        .table(&shifts.table),
                );
            }
            let shader = if sums.is_some() {
                &self.down
            } else {
                &self.down_first
            };
            let mut pass = GpuPass::new(shader, &spare).read(&other.samples);
            for across in &across {
                pass = pass.read(across);
            }
            if let Some(sums) = &sums {
                pass = pass.read(sums);
            }
            work.run(
                pass.number(scale)
                    .number(shifts.count as f32)
                    .table(&shifts.table),
            );
            let next = sums.unwrap_or_else(|| work.vector_scratch(size.width, size.height));
            sums = Some(std::mem::replace(&mut spare, next));
        }
        match sums {
            Some(sums) => {
                let pass = GpuPass::new(&self.finish, output).read(&current.samples);
                work.run(pass.read(&sums));
            }
            // There is nothing to compare with.
            None => self.copy(work, &current.samples, output),
        }
    }
}

/// Every shift by up to `search` samples, in groups.
fn shifts(search: usize, is_current: bool) -> Vec<Shifts> {
    let search = search.cast_signed();
    let mut all = Vec::new();
    for down in -search..=search {
        for across in -search..=search {
            if !(is_current && down == 0 && across == 0) {
                all.push([across as f32, down as f32]);
            }
        }
    }
    all.chunks(SHIFTS)
        .map(|shifts| {
            let mut table = shifts.concat();
            table.resize(2 * SHIFTS, 0.0);
            Shifts {
                count: shifts.len(),
                table: Arc::from(table),
            }
        })
        .collect()
}

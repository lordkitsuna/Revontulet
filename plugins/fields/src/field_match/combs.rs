//! How combed a candidate is: the most combed samples that any block has. After VFM of
//! vivtc (LGPL-2.1-or-later).

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;
use revontulet_api::SampleFormat;

use super::candidates;
use super::candidates::Candidate;
use super::candidates::Rows;
use super::comparison;
use crate::blocks::REDUCED_BY;
use crate::levels;
use crate::number::Exact;

/// What counts as combed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CombLimits {
    /// By how much a row has to stand out from those above and below.
    pub threshold: i32,
    /// Half the size of a block. Blocks overlap by half.
    pub half_width: usize,
    pub half_height: usize,
}

/// The planes to look at: the first one, or all three.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CombPlanes {
    pub luma: PlaneSize,
    pub chroma: Option<PlaneSize>,
}

/// Which samples of a plane are combed.
struct Mask {
    samples: Vec<bool>,
    width: usize,
}

impl Mask {
    fn new<T: Exact>(rows: &Rows<'_, T>, candidate: Candidate, field: usize, limit: i32) -> Self {
        let height = rows.current.len();
        let width = rows.current[0].len();
        let mut samples = Vec::with_capacity(width * height);
        let row = |y: usize| rows.woven(candidate, field, y);
        for y in 0..height {
            // Rows beyond the edges are mirrored.
            let above = row(if y > 0 { y - 1 } else { 1 });
            let below = row(if y + 1 < height {
                y + 1
            } else {
                y.saturating_sub(1)
            });
            let far_above = row(if y >= 2 { y - 2 } else { y + 2 });
            let far_below = row(if y + 2 < height {
                y + 2
            } else {
                y.saturating_sub(2)
            });
            let own = row(y);
            samples.extend((0..width).map(|x| {
                let (above, own, below) = (above[x].level(), own[x].level(), below[x].level());
                let (over, under) = (own - above, own - below);
                let stands_out =
                    (over > limit && under > limit) || (over < -limit && under < -limit);
                let far = far_above[x].level() + far_below[x].level();
                stands_out && (far + 4 * own - 3 * (above + below)).abs() > 6 * limit
            }));
        }
        Self { samples, width }
    }

    fn at(&self, x: usize, y: usize) -> bool {
        self.samples[y * self.width + x]
    }

    fn height(&self) -> usize {
        self.samples.len() / self.width
    }

    /// Whether a sample inside the plane is combed together with one next to it.
    fn is_joined(&self, x: usize, y: usize) -> bool {
        if x == 0 || y == 0 || x + 1 >= self.width || y + 1 >= self.height() || !self.at(x, y) {
            return false;
        }
        let near = (y - 1..=y + 1).flat_map(|y| (x - 1..=x + 1).map(move |x| (x, y)));
        near.filter(|&(x, y)| self.at(x, y)).count() > 1
    }
}

/// The rows of chroma whose combs count in row `y` of the luma: its own, and in 4:2:0
/// the next one if that goes on there.
fn chroma_rows(y: usize, is_halved: bool) -> [Option<usize>; 2] {
    if !is_halved {
        return [Some(y), None];
    }
    let own = y / 2;
    let other = if y % 2 == 1 {
        Some(own + 1).filter(|row| row % 2 == 1)
    } else {
        own.checked_sub(1).filter(|row| row % 2 == 0)
    };
    [Some(own), other]
}

/// The most combed samples in a block. `planes` holds the rows of each plane to look at.
pub(crate) fn most_combed<T: Exact>(
    planes: &[Rows<'_, T>],
    candidate: Candidate,
    field: usize,
    limits: CombLimits,
) -> usize {
    let masks: Vec<Mask> = planes
        .iter()
        .map(|rows| Mask::new(rows, candidate, field, limits.threshold))
        .collect();
    let (luma, chroma) = masks.split_first().expect("there is a first plane");
    let (width, height) = (luma.width, luma.height());
    let mut merged = luma.samples.clone();
    if let Some(size) = chroma.first() {
        let halves = (size.width < width, size.height() < height);
        for (y, row) in merged.chunks_exact_mut(width).enumerate() {
            for from in chroma_rows(y, halves.1).into_iter().flatten() {
                for (x, sample) in row.iter_mut().enumerate() {
                    let x = if halves.0 { x / 2 } else { x };
                    *sample |= chroma.iter().any(|mask| {
                        x < mask.width && from < mask.height() && mask.is_joined(x, from)
                    });
                }
            }
        }
    }
    let across = width.div_ceil(limits.half_width);
    let down = height.div_ceil(limits.half_height);
    let mut counts = vec![0; across * down];
    for y in 1..height.saturating_sub(1) {
        let row = |y: usize| &merged[y * width..(y + 1) * width];
        let (above, own, below) = (row(y - 1), row(y), row(y + 1));
        for x in 0..width {
            if above[x] && own[x] && below[x] {
                counts[y / limits.half_height * across + x / limits.half_width] += 1;
            }
        }
    }
    let count = |x: usize, y: usize| {
        if x < across && y < down {
            counts[y * across + x]
        } else {
            0
        }
    };
    let mut most = 0;
    for y in 0..down {
        for x in 0..across {
            let block = count(x, y) + count(x + 1, y) + count(x, y + 1) + count(x + 1, y + 1);
            most = most.max(block);
        }
    }
    most
}

/// The same on the GPU.
pub(crate) struct CombShaders {
    limits: CombLimits,
    planes: CombPlanes,
    mask: GpuShader,
    merged: GpuShader,
    row_counts: GpuShader,
    counts: GpuShader,
    blocks: GpuShader,
    most: GpuShader,
}

impl CombShaders {
    pub(crate) fn new(sample: SampleFormat, limits: CombLimits, planes: CombPlanes) -> Self {
        let mask = format!(
            "{}{}
const LIMIT = {};
fn kept(at: vec2<i32>) -> i32 {{
    return level(woven(i32(candidate()), i32(field()), at));
}}
fn pixel(at: vec2<i32>) -> f32 {{
    // Nothing asks for the combs of this candidate.
    if tries(vec2(0, 0)) == 0.0 && chosen(vec2(0, 0)) != candidate() {{ return 0.0; }}
    let last = target_size().y - 1;
    let y = at.y;
    let own = kept(at);
    let above = kept(vec2(at.x, select(1, y - 1, y > 0)));
    let below = kept(vec2(at.x, select(y - 1, y + 1, y < last)));
    let over = own - above;
    let under = own - below;
    if !((over > LIMIT && under > LIMIT) || (over < -LIMIT && under < -LIMIT)) {{ return 0.0; }}
    let far = kept(vec2(at.x, select(y + 2, y - 2, y >= 2)))
        + kept(vec2(at.x, select(max(y - 2, 0), y + 2, y + 2 <= last)));
    return select(0.0, 1.0, abs(far + 4 * own - 3 * (above + below)) > 6 * LIMIT);
}}
",
            levels::text(sample),
            candidates::TEXT,
            limits.threshold,
        );
        let chroma = planes.chroma.unwrap_or(planes.luma);
        let merged = format!(
            "
const HALVES_X = {};
const HALVES_Y = {};
fn combed(plane: i32, at: vec2<i32>) -> bool {{
    if plane == 0 {{ return u(at) > 0.0; }}
    return v(at) > 0.0;
}}
fn is_joined(at: vec2<i32>) -> bool {{
    if any(at < vec2(1, 1)) || any(at + 1 >= u_size()) {{ return false; }}
    for (var plane = 0; plane < 2; plane++) {{
        if !combed(plane, at) {{ continue; }}
        for (var y = -1; y <= 1; y++) {{
            for (var x = -1; x <= 1; x++) {{
                if (x != 0 || y != 0) && combed(plane, at + vec2(x, y)) {{ return true; }}
            }}
        }}
    }}
    return false;
}}
fn pixel(at: vec2<i32>) -> f32 {{
    if luma(at) > 0.0 {{ return 1.0; }}
    let x = select(at.x, at.x / 2, HALVES_X);
    if !HALVES_Y {{ return select(0.0, 1.0, is_joined(vec2(x, at.y))); }}
    let own = at.y / 2;
    if is_joined(vec2(x, own)) {{ return 1.0; }}
    // The next row if that goes on here.
    let is_odd = (at.y & 1) == 1;
    let other = select(own - 1, own + 1, is_odd);
    let goes_on = other >= 0 && ((other & 1) == 1) == is_odd;
    return select(0.0, 1.0, goes_on && is_joined(vec2(x, other)));
}}
",
            chroma.width < planes.luma.width,
            chroma.height < planes.luma.height,
        );
        let row_counts = format!(
            "
const HALF = {};
fn pixel(at: vec2<i32>) -> f32 {{
    if at.y < 1 || at.y + 1 >= target_size().y {{ return 0.0; }}
    var count = 0.0;
    for (var x = at.x * HALF; x < min((at.x + 1) * HALF, mask_size().x); x++) {{
        let own = vec2(x, at.y);
        count += mask(own - vec2(0, 1)) * mask(own) * mask(own + vec2(0, 1));
    }}
    return count;
}}
",
            limits.half_width
        );
        let counts = format!(
            "
const HALF = {};
fn pixel(at: vec2<i32>) -> f32 {{
    var count = 0.0;
    for (var y = at.y * HALF; y < min((at.y + 1) * HALF, rows_size().y); y++) {{
        count += rows(vec2(at.x, y));
    }}
    return count;
}}
",
            limits.half_height
        );
        let blocks = "
fn count(at: vec2<i32>) -> f32 {
    if any(at >= counts_size()) { return 0.0; }
    return counts(at);
}
fn pixel(at: vec2<i32>) -> f32 {
    return count(at) + count(at + vec2(1, 0)) + count(at + vec2(0, 1)) + count(at + vec2(1, 1));
}
";
        let most = format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    var most = 0.0;
    for (var y = 0; y < {REDUCED_BY}; y++) {{
        for (var x = 0; x < {REDUCED_BY}; x++) {{
            most = max(most, blocks(at * {REDUCED_BY} + vec2(x, y)));
        }}
    }}
    return most;
}}
"
        );
        Self {
            limits,
            planes,
            mask: comparison::around(GpuShader::new(mask))
                .source("chosen")
                .source("tries")
                .number("candidate")
                .number("field"),
            merged: GpuShader::new(merged)
                .source("luma")
                .source("u")
                .source("v"),
            row_counts: GpuShader::new(row_counts).source("mask"),
            counts: GpuShader::new(counts).source("rows"),
            blocks: GpuShader::new(blocks).source("counts"),
            most: GpuShader::new(most).source("blocks"),
        }
    }

    /// Gives a picture of one sample: the most combed samples in a block. It is 0 if the
    /// candidate is not the one in `chosen` and `tries` is 0.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        read: impl Fn(GpuPass, usize) -> GpuPass,
        field: usize,
        candidate: Candidate,
        chosen: &GpuPicture,
        tries: &GpuPicture,
    ) -> GpuPicture {
        let (limits, planes) = (self.limits, self.planes);
        let mut mask_of = |plane: usize, size: PlaneSize| {
            let mask = work.scratch(size.width, size.height);
            let pass = read(GpuPass::new(&self.mask, &mask), plane);
            let pass = pass.read(chosen).read(tries);
            work.run(pass.number(candidate.index() as f32).number(field as f32));
            mask
        };
        let PlaneSize { width, height, .. } = planes.luma;
        let mut mask = mask_of(0, planes.luma);
        if let Some(chroma) = planes.chroma {
            let (u, v) = (mask_of(1, chroma), mask_of(2, chroma));
            let merged = work.scratch(width, height);
            let pass = GpuPass::new(&self.merged, &merged).read(&mask);
            work.run(pass.read(&u).read(&v));
            mask = merged;
        }
        let mut across = width.div_ceil(limits.half_width);
        let mut down = height.div_ceil(limits.half_height);
        let mut run = |shader: &GpuShader, source: &GpuPicture, width: usize, height: usize| {
            let made = work.scratch(width, height);
            work.run(GpuPass::new(shader, &made).read(source));
            made
        };
        let rows = run(&self.row_counts, &mask, across, height);
        let counts = run(&self.counts, &rows, across, down);
        let mut most = run(&self.blocks, &counts, across, down);
        while across > 1 || down > 1 {
            (across, down) = (across.div_ceil(REDUCED_BY), down.div_ceil(REDUCED_BY));
            most = run(&self.most, &most, across, down);
        }
        most
    }
}

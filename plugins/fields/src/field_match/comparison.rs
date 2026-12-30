//! Which of two candidates fits the current field better. After VFM of vivtc
//! (LGPL-2.1-or-later).
//!
//! It looks where the two differ, and there at how well each lies between the rows of
//! the current field.

use std::ops::Range;

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;
use revontulet_api::SampleFormat;

use super::candidates;
use super::candidates::Candidate;
use super::candidates::Rows;
use super::totals::BLOCK;
use super::totals::Sums;
use super::totals::TotalShader;
use crate::levels;
use crate::number::Exact;
use crate::wide;

/// Differences count from this many steps of 8-bit video on, and count as large from the
/// second one on.
const DIFFERENT: i32 = 3;
const VERY_DIFFERENT: i32 = 19;
/// How badly a row has to fit, in sixths of a step, to count, and to count as motion.
const MISFIT: i32 = 23;
const MOTION: i32 = 42;

/// A plane to compare.
pub(crate) struct Compared {
    pub plane: usize,
    pub size: PlaneSize,
    /// Columns at each side that are left out.
    pub margin: usize,
    /// Rows that are left out, such as those with subtitles.
    pub ignored: Range<usize>,
}

/// How badly the first and the second candidate fit.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Misfits {
    /// Everywhere where they differ.
    any: [u64; 2],
    /// Where they differ much, and the places next to it do too.
    motion: [u64; 2],
    /// The same where that is so on one side only.
    edge: [u64; 2],
}

impl Compared {
    /// The rows that are looked at: even ones.
    fn rows(&self) -> impl Iterator<Item = usize> {
        let ignored = self.ignored.clone();
        (2..self.size.height.saturating_sub(2))
            .step_by(2)
            .filter(move |y| !ignored.contains(y))
    }

    fn lines(&self) -> usize {
        self.size.height.div_ceil(2)
    }

    /// Adds up how badly two candidates fit in this plane.
    pub(crate) fn add<T: Exact>(
        &self,
        rows: &Rows<'_, T>,
        field: usize,
        candidates: [Candidate; 2],
        step: i32,
        misfits: &mut Misfits,
    ) {
        let (width, lines) = (self.size.width, self.lines());
        let mut differences = Vec::with_capacity(width * lines);
        for line in 0..lines {
            let [one, other] =
                candidates.map(|candidate| rows.woven(candidate, field, 2 * line + field));
            let both = one.iter().zip(other);
            differences.extend(both.map(|(one, other)| (one.level() - other.level()).abs()));
        }
        let differences = Differences {
            samples: &differences,
            width,
            lines,
            height: self.size.height,
            step,
        };
        let mut above = vec![0; width];
        let mut below = vec![0; width];
        let mut next_line = None;
        for y in self.rows() {
            let line = y / 2 - field;
            if next_line == Some(line) {
                std::mem::swap(&mut above, &mut below);
            } else {
                differences.marks(line, &mut above);
            }
            differences.marks(line + 1, &mut below);
            next_line = Some(line + 1);
            let kept = |row: usize| rows.woven(Candidate::C, field, row);
            let row = y + 1 - field;
            let [far_above, own, far_below] = [kept(row - 2), kept(row), kept(row + 2)];
            let near = candidates.map(|candidate| {
                [line, line + 1].map(|line| rows.woven(candidate, field, 2 * line + field))
            });
            for x in self.margin..width.saturating_sub(self.margin) {
                let marks = above[x] | below[x];
                if marks == 0 {
                    continue;
                }
                let own = far_above[x].level() + 4 * own[x].level() + far_below[x].level();
                for (number, [above, below]) in near.iter().enumerate() {
                    let misfit = (3 * (above[x].level() + below[x].level()) - own).abs();
                    let more = u64::from(misfit.unsigned_abs());
                    if misfit > MISFIT * step && marks & 1 != 0 {
                        misfits.any[number] += more;
                    }
                    if misfit > MOTION * step {
                        if marks & 2 != 0 {
                            misfits.motion[number] += more;
                        }
                        if marks & 4 != 0 {
                            misfits.edge[number] += more;
                        }
                    }
                }
            }
        }
    }
}

/// How much two candidates differ, for the rows of the matched field only.
struct Differences<'samples> {
    samples: &'samples [i32],
    width: usize,
    lines: usize,
    /// Of the plane.
    height: usize,
    step: i32,
}

impl Differences<'_> {
    fn line(&self, line: usize) -> &[i32] {
        let start = line.min(self.lines - 1) * self.width;
        &self.samples[start..start + self.width]
    }

    /// Marks how much a line differs: 1 for any difference that is not alone, 2 more for
    /// a large one and 4 more for a large one that ends here.
    fn marks(&self, line: usize, marks: &mut [i32]) {
        marks.fill(0);
        if line == 0 || 2 * line + 2 >= self.height {
            return;
        }
        let (small, large) = (DIFFERENT * self.step, VERY_DIFFERENT * self.step);
        let [above, own, below] = [line - 1, line, line + 1].map(|line| self.line(line));
        for x in 1..self.width.saturating_sub(1) {
            if own[x] <= small {
                continue;
            }
            let near = x - 1..x + 2;
            let count = |line: &[i32], limit: i32| {
                line[near.clone()]
                    .iter()
                    .filter(|&&one| one > limit)
                    .count()
            };
            if count(above, small) + count(own, small) + count(below, small) < 2 {
                continue;
            }
            marks[x] = 1;
            if own[x] <= large {
                continue;
            }
            let (over, under) = (count(above, large), count(below, large));
            let all = over + count(own, large) + under;
            if all < 4 {
                continue;
            }
            if over > 0 && under > 0 {
                marks[x] = 3;
                continue;
            }
            let wide = x.saturating_sub(4)..(x + 5).min(self.width);
            let any = |line: &[i32]| line[wide.clone()].iter().any(|&one| one > large);
            let (over, under) = (any(above), any(below));
            let goes_on = (over && under)
                || (over && line > 1 && any(self.line(line - 2)))
                || (under && line + 2 < self.lines && any(self.line(line + 2)));
            if goes_on {
                marks[x] = 3;
            } else if all > 5 {
                marks[x] = 5;
            }
        }
    }
}

impl Misfits {
    /// Whether the second candidate fits better.
    pub(crate) fn prefer_second(&self, step: i32) -> bool {
        let step = step as f32;
        let floats = |both: [u64; 2]| both.map(|sum| sum as f32);
        let (any, edge) = (floats(self.any), floats(self.edge));
        let mut motion = floats(self.motion);
        let enough = 500.0 * step;
        let is_edge = larger(motion) < enough && larger(edge) >= enough;
        if is_edge && larger(edge) > 3.0 * smaller(edge) {
            motion = edge;
        }
        let (most, least) = (larger(motion), smaller(motion));
        // The originals divide all sums by 6 and round them. Without that, sums that
        // are less than 6 apart are not taken as equal.
        let sixth = 6.0 * step;
        let is_clear = (most >= 500.0 * sixth && least * 2.0 < most)
            || (most >= 1000.0 * sixth && least * 3.0 < most * 2.0)
            || (most >= 2000.0 * sixth && least * 5.0 < most * 4.0)
            || (most >= 4000.0 * sixth
                && most * smaller(any).max(6.0) > larger(any) * least.max(6.0))
            || (most > 0.005 * larger(any).max(6.0) && most > 150.0 * sixth && least * 2.0 < most);
        if is_clear {
            motion[0] > motion[1]
        } else {
            any[0] > any[1]
        }
    }
}

fn larger([one, other]: [f32; 2]) -> f32 {
    one.max(other)
}

fn smaller([one, other]: [f32; 2]) -> f32 {
    one.min(other)
}

/// The same on the GPU.
pub(crate) struct ComparisonShaders {
    differences: GpuShader,
    marks: GpuShader,
    /// Add up the misfits in blocks. One for each plane.
    block_sums: Vec<GpuShader>,
    total: TotalShader,
    choice: GpuShader,
}

impl ComparisonShaders {
    pub(crate) fn new(sample: SampleFormat, planes: &[Compared]) -> Self {
        let step = levels::step(sample);
        let level = levels::text(sample);
        let differences = format!(
            "{level}{}
fn pixel(at: vec2<i32>) -> f32 {{
    let row = vec2(at.x, 2 * at.y + i32(field()));
    let one = level(woven(i32(chosen(vec2(0, 0))), i32(field()), row));
    return f32(abs(one - level(woven(i32(second()), i32(field()), row))));
}}
",
            candidates::TEXT
        );
        let marks = format!(
            "
const SMALL = {:?};
const LARGE = {:?};
fn is_large(x: i32, line: i32) -> bool {{ return differences(vec2(x, line)) > LARGE; }}
fn count(x: i32, line: i32, limit: f32) -> i32 {{
    var count = 0;
    for (var near = x - 1; near <= x + 1; near++) {{
        if differences(vec2(near, line)) > limit {{ count++; }}
    }}
    return count;
}}
fn any_large(x: i32, line: i32) -> bool {{
    for (var near = x - 4; near <= x + 4; near++) {{
        if near >= 0 && near < target_size().x && is_large(near, line) {{ return true; }}
    }}
    return false;
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let x = at.x;
    let line = at.y;
    if line == 0 || 2 * line + 2 >= i32(height()) || x < 1 || x + 1 >= target_size().x {{
        return 0.0;
    }}
    let own = differences(at);
    if own <= SMALL {{ return 0.0; }}
    if count(x, line - 1, SMALL) + count(x, line, SMALL) + count(x, line + 1, SMALL) < 2 {{
        return 0.0;
    }}
    if own <= LARGE {{ return 1.0; }}
    let above = count(x, line - 1, LARGE);
    let below = count(x, line + 1, LARGE);
    let all = above + count(x, line, LARGE) + below;
    if all < 4 {{ return 1.0; }}
    if above > 0 && below > 0 {{ return 3.0; }}
    let over = any_large(x, line - 1);
    let under = any_large(x, line + 1);
    if over && under {{ return 3.0; }}
    if over && line > 1 && any_large(x, line - 2) {{ return 3.0; }}
    if under && line + 2 < target_size().y && any_large(x, line + 2) {{ return 3.0; }}
    return select(1.0, 5.0, all > 5);
}}
",
            (DIFFERENT * step) as f32,
            (VERY_DIFFERENT * step) as f32,
        );
        let block_sums = planes.iter().map(|plane| {
            let text = format!(
                "{level}{}{}
const MARGIN = {};
fn kept(at: vec2<i32>) -> i32 {{ return level(current(at)); }}
fn sample(candidate: i32, at: vec2<i32>) -> i32 {{
    return level(woven(candidate, i32(field()), at));
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let height = current_size().y;
    let across = target_size().x / 3;
    let kind = at.x / across;
    let bit = 1 << u32(kind);
    let limit = select({}, {}, kind == 0);
    let field = i32(field());
    let first = i32(chosen(vec2(0, 0)));
    let second = i32(second());
    let start = vec2(at.x % across, at.y) * {BLOCK};
    let end = min(start.x + {BLOCK}, current_size().x - MARGIN);
    var sums = vec4<f32>(0.0);
    for (var y = 2 * start.y + 2; y < 2 * (start.y + {BLOCK}) + 2; y += 2) {{
        if y + 2 >= height || (y >= {} && y < {}) {{ continue; }}
        let line = y / 2 - field;
        let row = y + 1 - field;
        let near = 2 * line + field;
        for (var x = max(start.x, MARGIN); x < end; x++) {{
            let found = i32(marks(vec2(x, line))) | i32(marks(vec2(x, line + 1)));
            if (found & bit) == 0 {{ continue; }}
            let own = kept(vec2(x, row - 2)) + 4 * kept(vec2(x, row)) + kept(vec2(x, row + 2));
            let above = vec2(x, near);
            let below = vec2(x, near + 2);
            let one = abs(3 * (sample(first, above) + sample(first, below)) - own);
            let other = abs(3 * (sample(second, above) + sample(second, below)) - own);
            if one > limit {{ sums = vec4(added(sums.xy, f32(one)), sums.zw); }}
            if other > limit {{ sums = vec4(sums.xy, added(sums.zw, f32(other))); }}
        }}
    }}
    return sums;
}}
",
                candidates::TEXT,
                wide::TEXT,
                plane.margin,
                MOTION * step,
                MISFIT * step,
                plane.ignored.start,
                plane.ignored.end,
            );
            around(GpuShader::new(text))
                .source("chosen")
                .source("marks")
                .number("field")
                .number("second")
        });
        let block_sums = block_sums.collect();
        Self {
            differences: around(GpuShader::new(differences))
                .source("chosen")
                .number("field")
                .number("second"),
            marks: GpuShader::new(marks).source("differences").number("height"),
            block_sums,
            total: TotalShader::new(),
            choice: choice(planes.len(), step),
        }
    }

    /// Compares the candidate whose number is in `chosen` with `second`. The result has
    /// the number of the better one.
    pub(crate) fn run(
        &self,
        work: &mut GpuWork,
        planes: &[Compared],
        read: impl Fn(GpuPass, usize) -> GpuPass,
        field: usize,
        chosen: &GpuPicture,
        second: Candidate,
    ) -> GpuPicture {
        let (field, second) = (field as f32, second.index() as f32);
        let mut totals = Vec::with_capacity(planes.len());
        for (plane, block_sums) in planes.iter().zip(&self.block_sums) {
            let PlaneSize { width, height, .. } = plane.size;
            let differences = work.scratch(width, plane.lines());
            let pass = read(GpuPass::new(&self.differences, &differences), plane.plane);
            work.run(pass.read(chosen).number(field).number(second));
            let marks = work.scratch(width, plane.lines());
            let pass = GpuPass::new(&self.marks, &marks).read(&differences);
            work.run(pass.number(height as f32));
            // One kind for each of `Misfits`.
            let sums = Sums::of_blocks(work, 3, width, plane.lines());
            let pass = read(GpuPass::new(block_sums, &sums.picture), plane.plane);
            work.run(pass.read(chosen).read(&marks).number(field).number(second));
            totals.push(self.total.run(work, sums));
        }
        let better = work.scratch(1, 1);
        let mut pass = GpuPass::new(&self.choice, &better);
        for total in &totals {
            pass = pass.read(total);
        }
        work.run(pass.read(chosen).number(second));
        better
    }
}

/// Declares the frames that [`candidates::TEXT`] reads.
pub(crate) fn around(shader: GpuShader) -> GpuShader {
    shader.source("before").source("current").source("after")
}

/// [`Misfits::prefer_second`] as a shader. It adds up the totals of the planes.
fn choice(planes: usize, step: i32) -> GpuShader {
    use std::fmt::Write;

    let mut all = String::new();
    for plane in 0..planes {
        write!(
            all,
            "
    let more{plane} = total{plane}(vec2(kind, 0));
    sums = vec4(joined(sums.xy, more{plane}.xy), joined(sums.zw, more{plane}.zw));"
        )
        .expect("a string takes all text");
    }
    let text = format!(
        "{}
const STEP = {:?};
const SIXTH = 6.0 * STEP;
fn misfits(kind: i32) -> vec2<f32> {{
    var sums = vec4<f32>(0.0);{all}
    return vec2(sums.x * 65536.0 + sums.y, sums.z * 65536.0 + sums.w);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let every = misfits(0);
    let edge = misfits(2);
    var motion = misfits(1);
    let edge_most = max(edge.x, edge.y);
    let enough = 500.0 * STEP;
    if max(motion.x, motion.y) < enough && edge_most >= enough
        && edge_most > 3.0 * min(edge.x, edge.y) {{ motion = edge; }}
    let most = max(motion.x, motion.y);
    let least = min(motion.x, motion.y);
    let every_most = max(every.x, every.y);
    let is_clear = (most >= 500.0 * SIXTH && least * 2.0 < most)
        || (most >= 1000.0 * SIXTH && least * 3.0 < most * 2.0)
        || (most >= 2000.0 * SIXTH && least * 5.0 < most * 4.0)
        || (most >= 4000.0 * SIXTH
            && most * max(min(every.x, every.y), 6.0) > every_most * max(least, 6.0))
        || (most > 0.005 * max(every_most, 6.0) && most > 150.0 * SIXTH && least * 2.0 < most);
    let used = select(every, motion, is_clear);
    return select(chosen(vec2(0, 0)), second(), used.x > used.y);
}}
",
        wide::TEXT,
        step as f32
    );
    let mut shader = GpuShader::new(text);
    for plane in 0..planes {
        shader = shader.vector_source(&format!("total{plane}"));
    }
    shader.source("chosen").number("second")
}

//! Which samples stand still over three frames, in each field on its own.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneSize;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::settings::NAME;
use super::settings::TdeintContrast;
use crate::levels;
use crate::number::Exact;
use crate::rows;

/// From how much change on a sample moves. Numbers are those of [`levels`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub contrast: TdeintContrast,
    pub uses_diagonals: bool,
    pub noise: i32,
    pub least: i32,
    pub most: i32,
    /// How many of the 8 samples around one have to stand still if it is in doubt.
    pub still_neighbours: usize,
}

/// How much closer rows and columns of a plane are than those of a full picture's field:
/// how often to halve their differences.
#[derive(Clone, Copy, Debug)]
struct Halvings {
    rows: u32,
    columns: u32,
}

/// A sample whose change is within the strict limits in all three frames.
const IS_STILL: u8 = 1;
/// The same with limits that are twice as wide.
const MAY_BE_STILL: u8 = 2;

struct Still {
    output: ClipInfo,
    sample: SampleFormat,
    limits: Limits,
    /// For the first plane and the others.
    marks: [GpuShader; 2],
    result: GpuShader,
    nothing: GpuShader,
}

/// A clip of 8-bit samples: 1 where the samples of frame `n` and the two after it are the
/// same but for noise, and 0 elsewhere. Frames that miss one of those are all 0.
pub(crate) fn still(clip: Clip, limits: Limits) -> Clip {
    let input = clip.info().clone();
    let mut output = input.clone();
    output.sample = SampleFormat::U8;
    let filter = Still {
        marks: [0, 1].map(|plane| marks(input.sample, limits, halvings(&input, plane))),
        result: result(limits.still_neighbours),
        nothing: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return 0.0; }"),
        sample: input.sample,
        output,
        limits,
    };
    Clip::from_filter(vec![clip], filter)
}

fn halvings(info: &ClipInfo, plane: usize) -> Halvings {
    // A plane that does not exist is never read.
    let halves = |size: fn(&PlaneSize) -> usize| {
        let of = |plane| info.plane_size(plane).as_ref().map(size);
        plane > 0 && of(plane) < of(0)
    };
    Halvings {
        rows: if halves(|size| size.height) { 2 } else { 1 },
        columns: u32::from(halves(|size| size.width)),
    }
}

/// Marks each sample with [`IS_STILL`] and [`MAY_BE_STILL`].
fn marks(sample: SampleFormat, limits: Limits, halvings: Halvings) -> GpuShader {
    let mut text = format!(
        "{}{}
const NOISE = {};
const LEAST = {};
const MOST = {};
struct Seen {{ own: i32, contrast: i32 }}
fn is_within(change: i32, contrast: i32) -> bool {{
    return change <= min(max(contrast + NOISE, LEAST), MOST);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    let one = see_one(at);
    let two = see_two(at);
    let three = see_three(at);
    let changes = abs(vec3(one.own - two.own, two.own - three.own, one.own - three.own));
    let contrasts = min(
        vec3(one.contrast, two.contrast, one.contrast),
        vec3(two.contrast, three.contrast, three.contrast)
    );
    var is_still = true;
    var may_be = true;
    for (var pair = 0; pair < 3; pair++) {{
        is_still = is_still && is_within(changes[pair], (contrasts[pair] + 2) >> 2u);
        may_be = may_be && is_within(changes[pair], (contrasts[pair] + 1) >> 1u);
    }}
    return select(0.0, {IS_STILL}.0, is_still) + select(0.0, {MAY_BE_STILL}.0, may_be);
}}
",
        levels::text(sample),
        rows::TEXT,
        limits.noise,
        limits.least,
        limits.most,
    );
    for frame in ["one", "two", "three"] {
        text.push_str(&contrast_text(frame, limits, halvings));
    }
    let mut shader = GpuShader::new(text);
    for frame in ["one", "two", "three"] {
        shader = shader.source(frame);
    }
    shader
}

/// WGSL for [`contrast`] in the picture called `frame`.
fn contrast_text(frame: &str, limits: Limits, halvings: Halvings) -> String {
    let Halvings { rows, columns } = halvings;
    let diagonals = if limits.uses_diagonals { 1 } else { 0 };
    let result = match limits.contrast {
        TdeintContrast::Compensated => format!(
            "
    let down = (reach(own, vertical) + {}) >> {rows}u;
    let across = (reach(own, horizontal) + {}) >> {columns}u;
    return Seen(own, max(down, across));",
            half_of(rows),
            half_of(columns),
        ),
        TdeintContrast::Largest => "
    return Seen(own, max(reach(own, vertical), reach(own, horizontal)));"
            .to_owned(),
        TdeintContrast::Range => "
    let least = min(own, min(vertical.x, horizontal.x));
    return Seen(own, max(own, max(vertical.y, horizontal.y)) - least);"
            .to_owned(),
    };
    // All three functions call this one, so it comes with the first.
    let shared = if frame == "one" {
        "
fn reach(own: i32, range: vec2<i32>) -> i32 {
    return max(abs(own - range.x), abs(own - range.y));
}
"
    } else {
        ""
    };
    format!(
        "{shared}
fn see_{frame}(at: vec2<i32>) -> Seen {{
    let size = {frame}_size();
    let own = level({frame}(at));
    let left = mirrored(at.x, -1, size.x);
    let right = mirrored(at.x, 1, size.x);
    let one_side = level({frame}(vec2(left, at.y)));
    let other_side = level({frame}(vec2(right, at.y)));
    let horizontal = vec2(min(one_side, other_side), max(one_side, other_side));
    let above = mirrored(at.y, -2, size.y);
    let below = mirrored(at.y, 2, size.y);
    let columns = vec3(at.x, left, right);
    var vertical = vec2(2147483647, -2147483647);
    for (var i = 0; i <= 2 * {diagonals}; i++) {{
        let up = level({frame}(vec2(columns[i], above)));
        let down = level({frame}(vec2(columns[i], below)));
        vertical = vec2(min(vertical.x, min(up, down)), max(vertical.y, max(up, down)));
    }}{result}
}}
"
    )
}

/// What to add before halving that many times, to round.
fn half_of(halvings: u32) -> i32 {
    (1 << halvings) / 2
}

/// Decides about those that may stand still.
fn result(neighbours: usize) -> GpuShader {
    let text = format!(
        "{}
fn is_still(at: vec2<i32>) -> i32 {{ return i32(marks(at)) & {IS_STILL}; }}
fn pixel(at: vec2<i32>) -> f32 {{
    let own = i32(marks(at));
    if (own & {IS_STILL}) != 0 {{ return 1.0; }}
    if (own & {MAY_BE_STILL}) == 0 {{ return 0.0; }}
    let size = marks_size();
    let columns = vec3(mirrored(at.x, -1, size.x), at.x, mirrored(at.x, 1, size.x));
    let above = mirrored(at.y, -2, size.y);
    let below = mirrored(at.y, 2, size.y);
    var count = is_still(vec2(columns.x, at.y)) + is_still(vec2(columns.z, at.y));
    for (var i = 0; i < 3; i++) {{
        count += is_still(vec2(columns[i], above)) + is_still(vec2(columns[i], below));
    }}
    return select(0.0, 1.0, count >= {neighbours});
}}
",
        rows::TEXT
    );
    GpuShader::new(text).source("marks")
}

/// A row of a field, with those above and below it in the same field.
struct Around<'frames, T> {
    above: &'frames [T],
    own: &'frames [T],
    below: &'frames [T],
}

impl<T: Exact> Around<'_, T> {
    /// The contrast around column `x`. `left` and `right` are the columns beside it.
    fn contrast(
        &self,
        x: usize,
        [left, right]: [usize; 2],
        limits: Limits,
        halvings: Halvings,
    ) -> i32 {
        let own = self.own[x].level();
        let (one, other) = (self.own[left].level(), self.own[right].level());
        let horizontal = (one.min(other), one.max(other));
        let (up, down) = (self.above[x].level(), self.below[x].level());
        let mut vertical = (up.min(down), up.max(down));
        if limits.uses_diagonals {
            for x in [left, right] {
                let (up, down) = (self.above[x].level(), self.below[x].level());
                vertical = (vertical.0.min(up).min(down), vertical.1.max(up).max(down));
            }
        }
        let reach = |(least, most): (i32, i32)| (own - least).abs().max((own - most).abs());
        match limits.contrast {
            TdeintContrast::Compensated => {
                let down = (reach(vertical) + half_of(halvings.rows)) >> halvings.rows;
                let across = (reach(horizontal) + half_of(halvings.columns)) >> halvings.columns;
                down.max(across)
            }
            TdeintContrast::Largest => reach(vertical).max(reach(horizontal)),
            TdeintContrast::Range => {
                let least = own.min(vertical.0).min(horizontal.0);
                own.max(vertical.1).max(horizontal.1) - least
            }
        }
    }
}

impl Still {
    fn measure<T: Exact>(
        &self,
        frames: [&Frame; 3],
        plane: usize,
        output: &mut FrameMut,
    ) -> Result<()> {
        let limits = self.limits;
        let halvings = halvings(&self.output, plane);
        let mut planes = Vec::with_capacity(frames.len());
        for frame in frames {
            planes.push(frame.rows::<T>(plane)?.collect::<Vec<_>>());
        }
        let (height, width) = (planes[0].len(), planes[0][0].len());
        let beside = |x| [-1, 1].map(|distance| rows::mirrored(x, distance, width));
        let is_within = |change, contrast: i32| {
            change <= (contrast + limits.noise).max(limits.least).min(limits.most)
        };
        let mut marks = Vec::with_capacity(width * height);
        let mut contrasts = vec![[0; 3]; width];
        for y in 0..height {
            for (frame, rows) in planes.iter().enumerate() {
                let around = Around {
                    above: rows[rows::mirrored(y, -2, height)],
                    own: rows[y],
                    below: rows[rows::mirrored(y, 2, height)],
                };
                for (x, contrasts) in contrasts.iter_mut().enumerate() {
                    contrasts[frame] = around.contrast(x, beside(x), limits, halvings);
                }
            }
            for (x, contrasts) in contrasts.iter().enumerate() {
                let own = [0, 1, 2].map(|frame: usize| planes[frame][y][x].level());
                let mut mark = IS_STILL | MAY_BE_STILL;
                for (one, other) in [(0, 1), (1, 2), (0, 2)] {
                    let change = (own[one] - own[other]).abs();
                    let contrast = contrasts[one].min(contrasts[other]);
                    if !is_within(change, (contrast + 2) >> 2) {
                        mark &= !IS_STILL;
                    }
                    if !is_within(change, (contrast + 1) >> 1) {
                        mark &= !MAY_BE_STILL;
                    }
                }
                marks.push(mark);
            }
        }
        let is_still = |x: usize, y: usize| marks[y * width + x] & IS_STILL != 0;
        for (y, row) in output.rows_mut::<u8>(plane)?.enumerate() {
            let near = [-2, 2].map(|distance| rows::mirrored(y, distance, height));
            for (x, sample) in row.iter_mut().enumerate() {
                let own = marks[y * width + x];
                let counts = own & IS_STILL != 0
                    || own & MAY_BE_STILL != 0 && {
                        let [left, right] = beside(x);
                        let around = near.iter().flat_map(|&y| [(left, y), (x, y), (right, y)]);
                        let around = around.chain([(left, y), (right, y)]);
                        around.filter(|&(x, y)| is_still(x, y)).count() >= limits.still_neighbours
                    };
                *sample = u8::from(counts);
            }
        }
        Ok(())
    }
}

impl Filter for Still {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for offset in 0..3 {
            requests.frame_clamped(0, n, offset);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let one = inputs.get(0, n)?;
        let frames = [
            one,
            inputs.get_clamped(0, n, 1)?,
            inputs.get_clamped(0, n, 2)?,
        ];
        let mut output = context.new_frame_like(one);
        let colour = one.properties().colour;
        let is_usable = n + 2 < self.output.frame_count
            && frames
                .iter()
                .all(|frame| frame.properties().colour == colour);
        for plane in 0..self.output.plane_count() {
            if !is_usable {
                for row in output.rows_mut::<u8>(plane)? {
                    row.fill(0);
                }
                continue;
            }
            match self.sample {
                SampleFormat::U8 => self.measure::<u8>(frames, plane, &mut output)?,
                SampleFormat::F32 => self.measure::<f32>(frames, plane, &mut output)?,
                _ => self.measure::<u16>(frames, plane, &mut output)?,
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Still {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let one = inputs.get(0, n)?;
        let frames = [
            &one,
            &inputs.get_clamped(0, n, 1)?,
            &inputs.get_clamped(0, n, 2)?,
        ];
        let colour = one.properties().colour;
        let is_usable = n + 2 < self.output.frame_count
            && frames
                .iter()
                .all(|frame| frame.properties().colour == colour);
        let mut work = GpuWork::new(one.properties().clone());
        for plane in 0..self.output.plane_count() {
            let output = GpuWork::output(plane);
            if !is_usable {
                work.run(GpuPass::new(&self.nothing, &output));
                continue;
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let marks = work.scratch(size.width, size.height);
            let mut pass = GpuPass::new(&self.marks[plane.min(1)], &marks);
            for frame in frames {
                pass = pass.read(&frame.plane(plane));
            }
            work.run(pass);
            work.run(GpuPass::new(&self.result, &output).read(&marks));
        }
        Ok(work)
    }
}

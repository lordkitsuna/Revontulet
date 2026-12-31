//! Sums over cells of a picture that tell how it still has to move to equal another one.
//!
//! This is the method of Lucas and Kanade (1981): where a picture has a slope, a small movement
//! changes its samples by slope times movement.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::found::IS_KNOWN;
use super::found::NAME;
use super::found::NUMBERS;
use super::moved;
use super::moved::View;
use super::settings::CameraEdges;
use crate::frames;
use crate::moved::Number;

/// Samples along each side of a cell.
pub(super) const CELL: usize = 16;

/// What there is of each cell, side by side: the sums of these products, of the slopes to the
/// right and down, and of the difference. Samples go from 0 to 1.
pub(super) const RIGHT_RIGHT: usize = 0;
pub(super) const RIGHT_DOWN: usize = 1;
pub(super) const DOWN_DOWN: usize = 2;
pub(super) const SQUARES: usize = 3;
pub(super) const RIGHT_CHANGE: usize = 4;
pub(super) const DOWN_CHANGE: usize = 5;
pub(super) const SUMS: usize = 6;

/// Cells with less in them than this share of what a strong one has count as flat.
const TEXTURED: f64 = 0.05;
/// So do those with a mean square of slopes below this: a third of a step of 8-bit video.
const LEAST: f64 = 0.1 / 255.0 / 255.0;

/// How well each cell tells how it moves: the smaller of the slopes' two main squares, which is 0
/// for an edge that could slide along itself (Shi and Tomasi 1994). `None` for flat cells and
/// for those with numbers that are not finite.
pub(super) fn textures(sums: &[f32]) -> Vec<Option<f64>> {
    let texture = |sums: &[f32; SUMS]| {
        let sums = sums.map(f64::from);
        let [right, both, down] = [sums[RIGHT_RIGHT], sums[RIGHT_DOWN], sums[DOWN_DOWN]];
        let least = 0.5 * (right + down - (right - down).hypot(2.0 * both));
        sums.iter().all(|sum| sum.is_finite()).then_some(least)
    };
    let all: Vec<_> = sums.as_chunks::<SUMS>().0.iter().map(texture).collect();
    let mut ranked: Vec<f64> = all.iter().flatten().copied().collect();
    ranked.sort_by(f64::total_cmp);
    // Not the strongest, which can be a caption.
    let strong = ranked.get(ranked.len() * 19 / 20).copied().unwrap_or(0.0);
    let limit = (TEXTURED * strong).max(LEAST * (CELL * CELL) as f64);
    let textured = |texture: Option<f64>| texture.filter(|&texture| texture >= limit);
    all.into_iter().map(textured).collect()
}

/// Input 0 is the clip, and 1 the numbers of the camera if there are any.
struct Slopes {
    info: ClipInfo,
    /// Of the clip.
    sample: SampleFormat,
    /// Which frame is compared, counted from this one. `None` compares the frame with itself, so
    /// that only its slopes count.
    offset: Option<isize>,
    moved: GpuShader,
    slopes: GpuShader,
    changes: GpuShader,
    laid_out: GpuShader,
}

/// How many whole cells there are across and down. A small picture is one.
pub(super) fn cells([width, height]: [usize; 2]) -> [usize; 2] {
    [width, height].map(|length| (length / CELL).max(1))
}

/// The slopes of each frame alone.
pub(super) fn of_frames(clip: Clip) -> Result<Clip> {
    slopes(clip, None, None)
}

/// The sums for the first plane, between each frame and the one `offset` later as the camera sees
/// it by `numbers`.
pub(super) fn between_frames(clip: Clip, numbers: Clip, offset: isize) -> Result<Clip> {
    slopes(clip, Some(numbers), Some(offset))
}

fn slopes(clip: Clip, numbers: Option<Clip>, offset: Option<isize>) -> Result<Clip> {
    let input = clip.info();
    let [across, down] = cells([input.width, input.height]);
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, across * SUMS, down);
    let most = input.sample.max_value().map_or(1.0, f32::from);
    let filter = Slopes {
        info: ClipInfo::try_new(shape, input.frame_count)?,
        sample: input.sample,
        offset,
        moved: moved::shader([1, 1], CameraEdges::Repeat),
        slopes: summed(
            most,
            "right * right, right * down, down * down, change * change",
        ),
        changes: summed(most, "right * change, down * change, 0.0, 0.0"),
        laid_out: laid_out(),
    };
    let inputs = std::iter::once(clip).chain(numbers);
    Ok(Clip::from_filter(inputs.collect(), filter))
}

impl Slopes {
    fn render_as<T: Number>(
        &self,
        [current, other]: [&Frame; 2],
        numbers: &[f32],
        output: &mut FrameMut,
    ) -> Result<()> {
        let view = View::<T>::new(other, 0, numbers, [1, 1])?;
        let current: Vec<&[T]> = current.rows::<T>(0)?.collect();
        let (width, height) = (current[0].len(), current.len());
        let mut moved = Vec::with_capacity(width * height);
        for y in 0..height {
            moved.extend((0..width).map(|x| view.sample([x, y])));
        }
        let moved = |x: usize, y: usize| moved[y * width + x];
        let scale = 1.0 / self.sample.max_value().map_or(1.0, f32::from);
        let half = 0.5 * scale;
        for (down, row) in output.rows_mut::<f32>(0)?.enumerate() {
            for (across, sums) in row.as_chunks_mut::<SUMS>().0.iter_mut().enumerate() {
                sums.fill(0.0);
                for y in (down * CELL..height).take(CELL) {
                    let (above, below) = (y.saturating_sub(1), (y + 1).min(height - 1));
                    for x in (across * CELL..width).take(CELL) {
                        let (left, next) = (x.saturating_sub(1), (x + 1).min(width - 1));
                        let right = (moved(next, y) - moved(left, y)) * half;
                        let down = (moved(x, below) - moved(x, above)) * half;
                        let change = (current[y][x].to_float() - moved(x, y)) * scale;
                        sums[RIGHT_RIGHT] += right * right;
                        sums[RIGHT_DOWN] += right * down;
                        sums[DOWN_DOWN] += down * down;
                        sums[SQUARES] += change * change;
                        sums[RIGHT_CHANGE] += right * change;
                        sums[DOWN_CHANGE] += down * change;
                    }
                }
            }
        }
        Ok(())
    }

    /// The other frame, if there is one.
    fn other(&self, n: usize) -> Option<usize> {
        frames::other(n, self.offset?, self.info.frame_count)
    }
}

impl Filter for Slopes {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        if let Some(other) = self.other(n) {
            requests.frame(0, other);
            requests.frame(1, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        frames::refuse_interlaced(NAME, current.properties())?;
        // Without a movement, all slopes are those of the frame itself, and nothing differs.
        let mut numbers = vec![0.0; NUMBERS];
        let mut pair = [current, current];
        if let Some(other) = self.other(n) {
            let other = inputs.get(0, other)?;
            let known: Vec<f32> = inputs
                .get(1, n)?
                .rows::<f32>(0)?
                .flatten()
                .copied()
                .collect();
            if known[IS_KNOWN] != 0.0 {
                numbers = known;
                pair[1] = other;
            }
        }
        let mut output = context.new_frame();
        match self.sample {
            SampleFormat::U8 => self.render_as::<u8>(pair, &numbers, &mut output)?,
            SampleFormat::F32 => self.render_as::<f32>(pair, &numbers, &mut output)?,
            _ => self.render_as::<u16>(pair, &numbers, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Slopes {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        frames::refuse_interlaced(NAME, frame.properties())?;
        let shape = frame.shape();
        let current = frame.plane(0);
        let mut work = GpuWork::new(FrameProperties::default());
        let mut moved = current.clone();
        if let Some(other) = self.other(n) {
            let other = inputs.get(0, other)?;
            moved = work.scratch(shape.width, shape.height);
            let pass = GpuPass::new(&self.moved, &moved).read(&current);
            work.run(pass.read(&other.plane(0)).read(&inputs.get(1, n)?.plane(0)));
        }
        let [across, down] = cells([shape.width, shape.height]);
        let sums = [&self.slopes, &self.changes].map(|shader| {
            let sums = work.vector_scratch(across, down);
            work.run(GpuPass::new(shader, &sums).read(&current).read(&moved));
            sums
        });
        let pass = GpuPass::new(&self.laid_out, &GpuWork::output(0));
        work.run(pass.read(&sums[0]).read(&sums[1]));
        Ok(work)
    }
}

/// As `Slopes::render_as`, for four of the products.
fn summed(most: f32, products: &str) -> GpuShader {
    let text = format!(
        "
fn pixel(cell: vec2<i32>) -> vec4<f32> {{
    let start = cell * {CELL};
    let end = min(start + {CELL}, current_size());
    var sums = vec4(0.0);
    for (var y = start.y; y < end.y; y++) {{
        for (var x = start.x; x < end.x; x++) {{
            let at = vec2(x, y);
            let half = 0.5 / {most:?};
            let right = (moved(at + vec2(1, 0)) - moved(at - vec2(1, 0))) * half;
            let down = (moved(at + vec2(0, 1)) - moved(at - vec2(0, 1))) * half;
            let change = (current(at) - moved(at)) / {most:?};
            sums += vec4({products});
        }}
    }}
    return sums;
}}
"
    );
    GpuShader::new(text).source("current").source("moved")
}

/// Puts the sums of each cell side by side.
fn laid_out() -> GpuShader {
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> f32 {{
    let cell = vec2(at.x / {SUMS}, at.y);
    let sum = at.x % {SUMS};
    if sum < 4 {{ return slopes(cell)[sum]; }}
    return changes(cell)[sum - 4];
}}
"
    );
    GpuShader::new(text)
        .vector_source("slopes")
        .vector_source("changes")
}

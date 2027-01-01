//! Showing another frame as the camera sees it now.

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
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::found::ACROSS;
use super::found::ALONG;
use super::found::Camera;
use super::found::DOWN;
use super::found::IS_KNOWN;
use super::found::RIGHT;
use super::settings::CameraCompensateSettings;
use super::settings::CameraEdges;
use crate::blocks;
use crate::frames;
use crate::moved::Number;

/// Input 0 is the clip, and 1 the numbers of the camera.
struct Moved {
    name: &'static str,
    info: ClipInfo,
    settings: CameraCompensateSettings,
    /// One for each plane.
    shaders: Vec<GpuShader>,
}

pub(crate) fn compensate_camera(
    clip: Clip,
    camera: &Camera,
    settings: &CameraCompensateSettings,
) -> Result<Clip> {
    const NAME: &str = "compensate_camera";
    camera.motion.check(&clip, NAME, "camera")?;
    let numbers = camera.motion.field(settings.offset, NAME)?.vectors.clone();
    Ok(moved(NAME, clip, numbers, settings))
}

/// Shows frames as `numbers` has them move. An offset of 0 moves each frame itself.
pub(super) fn moved(
    name: &'static str,
    clip: Clip,
    numbers: Clip,
    settings: &CameraCompensateSettings,
) -> Clip {
    let info = clip.info().clone();
    let planes = 0..info.plane_count();
    let ratios = planes.map(|plane| blocks::ratios(info.layout, plane));
    let filter = Moved {
        name,
        shaders: ratios
            .map(|ratio| shader(ratio, settings.beyond_edges))
            .collect(),
        settings: settings.clone(),
        info,
    };
    Clip::from_filter(vec![clip, numbers], filter)
}

/// How much each of four samples in a row counts for a place `part` of the way from the second
/// to the third: the cubic of Catmull and Rom.
fn weights(part: f32) -> [f32; 4] {
    let (square, cube) = (part * part, part * part * part);
    [
        -0.5 * part + square - 0.5 * cube,
        1.0 - 2.5 * square + 1.5 * cube,
        0.5 * part + 2.0 * square - 1.5 * cube,
        -0.5 * square + 0.5 * cube,
    ]
}

/// A plane of another frame, as the camera sees it now.
pub(super) struct View<'frame, T> {
    rows: Vec<&'frame [T]>,
    numbers: &'frame [f32],
    /// How many times narrower and lower it is than the first plane.
    ratio: [f32; 2],
}

impl<'frame, T: Number> View<'frame, T> {
    pub(super) fn new(
        other: &'frame Frame,
        plane: usize,
        numbers: &'frame [f32],
        ratio: [usize; 2],
    ) -> Result<Self> {
        Ok(Self {
            rows: other.rows::<T>(plane)?.collect(),
            numbers,
            ratio: ratio.map(|ratio| ratio as f32),
        })
    }

    fn size(&self) -> [usize; 2] {
        [self.rows[0].len(), self.rows.len()]
    }

    /// Where the sample is in the other frame.
    fn place(&self, at: [usize; 2]) -> [f32; 2] {
        let size = self.size();
        let middle =
            |side: usize| (at[side] as f32 + 0.5 - 0.5 * size[side] as f32) * self.ratio[side];
        let [right, down] = [middle(0), middle(1)];
        let (along, across) = (self.numbers[ALONG], self.numbers[ACROSS]);
        let turned = [along * right - across * down, across * right + along * down];
        [
            at[0] as f32 + (self.numbers[RIGHT] + turned[0]) / self.ratio[0],
            at[1] as f32 + (self.numbers[DOWN] + turned[1]) / self.ratio[1],
        ]
    }

    fn is_beyond(&self, at: [usize; 2]) -> bool {
        let (place, size) = (self.place(at), self.size());
        (0..2).any(|side| place[side] < 0.0 || place[side] > (size[side] - 1) as f32)
    }

    /// Beyond the edges, the last sample repeats.
    pub(super) fn sample(&self, at: [usize; 2]) -> f32 {
        let (place, size) = (self.place(at), self.size());
        let first = place.map(f32::floor);
        let held = |side: usize, step: usize| {
            (first[side] + step as f32 - 1.0).clamp(0.0, (size[side] - 1) as f32) as usize
        };
        let across = weights(place[0] - first[0]);
        let down = weights(place[1] - first[1]);
        let mut sum = 0.0;
        for (step, weight) in down.iter().enumerate() {
            let row = self.rows[held(1, step)];
            let mut part = 0.0;
            for (step, weight) in across.iter().enumerate() {
                part += row[held(0, step)].to_float() * weight;
            }
            sum += part * weight;
        }
        sum
    }
}

impl Moved {
    fn render_as<T: Number>(
        &self,
        [current, other]: [&Frame; 2],
        numbers: &[f32],
        output: &mut FrameMut,
    ) -> Result<()> {
        let most = self.info.sample.max_value().map_or(1.0, f32::from);
        for plane in 0..self.info.plane_count() {
            let ratio = blocks::ratios(self.info.layout, plane);
            let view = View::<T>::new(other, plane, numbers, ratio)?;
            let rows = output.rows_mut::<T>(plane)?.zip(current.rows::<T>(plane)?);
            for (y, (to, current)) in rows.enumerate() {
                for (x, (to, current)) in to.iter_mut().zip(current).enumerate() {
                    let shows_current = self.settings.beyond_edges == CameraEdges::Current
                        && view.is_beyond([x, y]);
                    *to = if shows_current {
                        *current
                    } else {
                        T::from_float(view.sample([x, y]), most)
                    };
                }
            }
        }
        Ok(())
    }
}

impl Filter for Moved {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        if let Some(other) = frames::other(n, self.settings.offset, self.info.frame_count) {
            requests.frame(0, other);
            requests.frame(1, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        frames::refuse_interlaced(self.name, current.properties())?;
        let Some(other) = frames::other(n, self.settings.offset, self.info.frame_count) else {
            return Ok(current.clone());
        };
        let other = inputs.get(0, other)?;
        let numbers: Vec<f32> = inputs
            .get(1, n)?
            .rows::<f32>(0)?
            .flatten()
            .copied()
            .collect();
        if numbers[IS_KNOWN] == 0.0
            || !frames::can_be_mixed(other.properties(), current.properties())
        {
            return Ok(current.clone());
        }
        let mut output = context.new_frame_like(current);
        let pair = [current, other];
        match self.info.sample {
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

impl GpuFilter for Moved {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        let properties = current.properties();
        frames::refuse_interlaced(self.name, properties)?;
        let Some(other) = frames::other(n, self.settings.offset, self.info.frame_count) else {
            return Ok(GpuWork::same(&current, properties.clone()));
        };
        let other = inputs.get(0, other)?;
        if !frames::can_be_mixed(other.properties(), properties) {
            return Ok(GpuWork::same(&current, properties.clone()));
        }
        let numbers = inputs.get(1, n)?.plane(0);
        let mut work = GpuWork::new(properties.clone());
        for (plane, shader) in self.shaders.iter().enumerate() {
            let pass = GpuPass::new(shader, &GpuWork::output(plane))
                .read(&current.plane(plane))
                .read(&other.plane(plane))
                .read(&numbers);
            work.run(pass);
        }
        Ok(work)
    }
}

/// As `Moved::render_as`.
pub(super) fn shader([across, down]: [usize; 2], edges: CameraEdges) -> GpuShader {
    let is_current = edges == CameraEdges::Current;
    let text = format!(
        "
const RATIO = vec2<f32>({across}.0, {down}.0);
fn number(index: i32) -> f32 {{ return camera(vec2(index, 0)); }}
fn weights(part: f32) -> vec4<f32> {{
    let square = part * part;
    let cube = square * part;
    return vec4(
        -0.5 * part + square - 0.5 * cube,
        1.0 - 2.5 * square + 1.5 * cube,
        0.5 * part + 2.0 * square - 1.5 * cube,
        -0.5 * square + 0.5 * cube,
    );
}}
fn row(at: vec2<i32>, across: vec4<f32>) -> f32 {{
    let samples = vec4(
        other(at + vec2(-1, 0)), other(at), other(at + vec2(1, 0)), other(at + vec2(2, 0)),
    );
    return dot(samples, across);
}}
fn pixel(at: vec2<i32>) -> f32 {{
    if number({IS_KNOWN}) == 0.0 {{ return current(at); }}
    let size = vec2<f32>(target_size());
    let place = (vec2<f32>(at) + 0.5 - 0.5 * size) * RATIO;
    let along = number({ALONG});
    let across = number({ACROSS});
    let turned = vec2(along * place.x - across * place.y, across * place.x + along * place.y);
    let to = vec2<f32>(at) + (vec2(number({RIGHT}), number({DOWN})) + turned) / RATIO;
    let is_beyond = any(to < vec2(0.0)) || any(to > size - 1.0);
    if is_beyond && {is_current} {{ return current(at); }}
    // Farther out, the last sample repeats as well.
    let held = clamp(to, vec2(-8.0), size + 8.0);
    let first = floor(held);
    let start = vec2<i32>(first);
    let columns = weights(held.x - first.x);
    let rows = weights(held.y - first.y);
    let samples = vec4(
        row(start + vec2(0, -1), columns), row(start, columns),
        row(start + vec2(0, 1), columns), row(start + vec2(0, 2), columns),
    );
    return dot(samples, rows);
}}
"
    );
    GpuShader::new(text)
        .source("current")
        .source("other")
        .source("camera")
}

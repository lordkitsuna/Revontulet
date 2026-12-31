//! The second filter: it adds up what the groups of all frames around a frame
//! give for it.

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
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::grouping::Grouping;
use super::groups;
use super::plane;
use crate::interlaced;

struct AddedUp {
    name: &'static str,
    output: ClipInfo,
    is_filtered: [bool; 3],
    /// How many frames before and after to look at.
    reach: usize,
    sum: GpuShader,
    copy: GpuShader,
}

/// `groups` is what the first filter makes of `clip`.
pub(crate) fn added_up(clip: Clip, groups: Clip, grouping: &Grouping) -> Clip {
    let settings = &grouping.settings;
    let filter = AddedUp {
        name: grouping.name,
        output: clip.info().clone(),
        is_filtered: std::array::from_fn(|plane| settings.filters(plane)),
        reach: settings.frames,
        sum: shader(2 * settings.frames + 1),
        copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return plane(at); }")
            .source("plane"),
    };
    Clip::from_filter(vec![clip, groups], filter)
}

/// Adds up the pictures of `count` frames. A place below 0 leaves its frame out.
fn shader(count: usize) -> GpuShader {
    use std::fmt::Write;

    let mut text = "
fn pixel(at: vec2<i32>) -> f32 {
    let height = i32(height());
    var sum = vec2<f32>(0.0);"
        .to_owned();
    for frame in 0..count {
        write!(
            text,
            "
    if place{frame}() >= 0.0 {{
        let top = at + vec2(0, 2 * i32(place{frame}()) * height);
        sum += vec2(groups{frame}(top), groups{frame}(top + vec2(0, height)));
    }}"
        )
        .expect("a string takes all text");
    }
    text.push_str("\n    return sum.x / sum.y * scale();\n}\n");
    let mut shader = GpuShader::new(text).number("height").number("scale");
    for frame in 0..count {
        shader = shader
            .source(&format!("groups{frame}"))
            .number(&format!("place{frame}"));
    }
    shader
}

impl AddedUp {
    /// The frames whose groups can have blocks of frame `n`, and which of their pictures it
    /// is. Beyond the ends of the clip the first filter repeated frames, so this repeats
    /// their pictures.
    fn origins(&self, n: usize) -> impl Iterator<Item = (usize, usize)> {
        let (reach, last) = (self.reach, self.output.frame_count - 1);
        (0..=2 * reach).map(move |at| {
            let frame = (n + at).saturating_sub(reach).min(last);
            (frame, n + reach - frame)
        })
    }

    /// `to_sample` turns a number of the sample format into a sample.
    fn add_up<T: Sample>(
        &self,
        groups: &[(&Frame, usize)],
        current: &Frame,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        let scale = 1.0 / plane::scale(self.output.sample);
        for plane in 0..self.output.plane_count() {
            if !self.is_filtered[plane] {
                for (to, from) in output.rows_mut::<T>(plane)?.zip(current.rows::<T>(plane)?) {
                    to.copy_from_slice(from);
                }
                continue;
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let mut pictures = Vec::with_capacity(groups.len());
            for (frame, place) in groups {
                let rows = frame.rows::<f32>(plane)?.skip(2 * place * size.height);
                pictures.push(rows.take(2 * size.height).collect::<Vec<_>>());
            }
            let mut sums = vec![0.0; size.width];
            let mut weights = vec![0.0; size.width];
            for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
                sums.fill(0.0);
                weights.fill(0.0);
                for rows in &pictures {
                    for (sum, number) in sums.iter_mut().zip(rows[y]) {
                        *sum += number;
                    }
                    for (weight, number) in weights.iter_mut().zip(rows[y + size.height]) {
                        *weight += number;
                    }
                }
                for ((to, sum), weight) in to.iter_mut().zip(&sums).zip(&weights) {
                    *to = to_sample(sum / weight * scale);
                }
            }
        }
        Ok(())
    }
}

impl Filter for AddedUp {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        for (frame, _) in self.origins(n) {
            requests.frame(1, frame);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        interlaced::refuse(self.name, current.properties())?;
        let mut frames = Vec::with_capacity(2 * self.reach + 1);
        for (frame, place) in self.origins(n) {
            let groups = inputs.get(1, frame)?;
            if groups::is_usable(groups.properties(), current.properties()) {
                frames.push((groups, place));
            }
        }
        let mut output = context.new_frame_like(current);
        // Casts hold numbers to the range of the type.
        match self.output.sample {
            SampleFormat::U8 => {
                self.add_up(&frames, current, &mut output, |number| (number + 0.5) as u8)?
            }
            SampleFormat::F32 => self.add_up(&frames, current, &mut output, |number| number)?,
            sample => {
                let most = sample.max_value().unwrap_or(u16::MAX);
                self.add_up(&frames, current, &mut output, |number| {
                    ((number + 0.5) as u16).min(most)
                })?;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for AddedUp {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        interlaced::refuse(self.name, current.properties())?;
        let mut work = GpuWork::new(current.properties().clone());
        for plane in 0..self.output.plane_count() {
            let output = GpuWork::output(plane);
            if !self.is_filtered[plane] {
                work.run(GpuPass::new(&self.copy, &output).read(&current.plane(plane)));
                continue;
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let mut pass = GpuPass::new(&self.sum, &output)
                .number(size.height as f32)
                .number(1.0 / plane::scale(self.output.sample));
            for (frame, place) in self.origins(n) {
                let groups = inputs.get(1, frame)?;
                let is_usable = groups::is_usable(groups.properties(), current.properties());
                let place = if is_usable { place as f32 } else { -1.0 };
                pass = pass.read(&groups.plane(plane)).number(place);
            }
            work.run(pass);
        }
        Ok(work)
    }
}

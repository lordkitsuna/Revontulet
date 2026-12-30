//! Fills in the missing rows from where [`choice`](super::choice) says.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use super::choice;
use super::choice::Origin;
use super::choice::Rules;
use super::choice::Window;
use super::settings::NAME;
use crate::number;
use crate::number::Exact;
use crate::number::Number;
use crate::rows;
use crate::times::Moment;
use crate::timing::Timing;

/// The clips to read.
pub(crate) struct Clips {
    pub clip: Clip,
    /// The marks of [`still`](super::still::still), if motion matters.
    pub still: Option<Clip>,
    pub guide: Option<Clip>,
}

struct Weave {
    timing: Timing,
    rules: Rules,
    widened_by: usize,
    links_planes: bool,
    /// The inputs with the marks and the guide.
    still_input: Option<usize>,
    guide_input: Option<usize>,
    collected: GpuShader,
    choices: GpuShader,
    widened: GpuShader,
    first: GpuShader,
    /// For the planes that follow the first one.
    others: GpuShader,
}

pub(crate) fn weave(
    clips: Clips,
    timing: Timing,
    rules: Rules,
    widened_by: usize,
    links_planes: bool,
) -> Clip {
    let Clips { clip, still, guide } = clips;
    let mut inputs = vec![clip];
    let mut add = |clip: Option<Clip>| {
        clip.map(|clip| {
            inputs.push(clip);
            inputs.len() - 1
        })
    };
    let (still_input, guide_input) = (add(still), add(guide));
    let info = &timing.output;
    let linked = (links_planes && info.plane_count() > 1).then(|| Halves::of(info, 1));
    let has_guide = guide_input.is_some();
    let filter = Weave {
        rules,
        widened_by,
        links_planes,
        still_input,
        guide_input,
        collected: choice::collected(rules.marks()),
        choices: choice::choices(info.sample, rules),
        widened: choice::widened(),
        first: woven(info.sample, has_guide, None),
        others: woven(info.sample, has_guide, linked),
        timing,
    };
    Clip::from_filter(inputs, filter)
}

/// Whether a plane has half the rows and columns of the first one.
#[derive(Clone, Copy, Debug)]
struct Halves {
    rows: bool,
    columns: bool,
}

impl Halves {
    fn of(info: &ClipInfo, plane: usize) -> Self {
        let size = |plane| info.plane_size(plane).expect("the plane exists");
        Self {
            rows: size(plane).height < size(0).height,
            columns: size(plane).width < size(0).width,
        }
    }
}

/// Makes a plane. If `linked`, it moves wherever the first one does.
fn woven(sample: SampleFormat, has_guide: bool, linked: Option<Halves>) -> GpuShader {
    let is_integer = sample != SampleFormat::F32;
    let mut text = format!(
        "{}{}",
        number::text(is_integer),
        if is_integer {
            "
fn mean(one: Number, other: Number) -> Number { return (one + other + 1) >> 1u; }
fn cubic(near: Number, far: Number) -> Number { return (19 * near - 3 * far + 16) >> 5u; }
"
        } else {
            "
fn mean(one: Number, other: Number) -> Number { return (one + other) * 0.5; }
fn cubic(near: Number, far: Number) -> Number { return near * (19.0 / 32.0) - far * (3.0 / 32.0); }
"
        }
    );
    text.push_str(rows::TEXT);
    if has_guide {
        text.push_str("fn new_sample(at: vec2<i32>) -> f32 { return guide(at); }\n");
    } else {
        text.push_str(
            "
fn row(at: vec2<i32>, distance: i32) -> Number {
    return Number(current(vec2(at.x, mirrored(at.y, distance, target_size().y))));
}
fn new_sample(at: vec2<i32>) -> f32 {
    let above = row(at, -1);
    let below = row(at, 1);
    if at.y < 3 || at.y + 3 >= target_size().y { return f32(mean(above, below)); }
    return f32(cubic(above + below, row(at, -3) + row(at, 3)));
}
",
        );
    }
    if let Some(halves) = linked {
        let y = if halves.rows {
            "2 * at.y - i32(missing())"
        } else {
            "at.y"
        };
        let x = if halves.columns { "2 * at.x" } else { "at.x" };
        text.push_str(&format!(
            "
fn origin(at: vec2<i32>) -> i32 {{
    let place = vec2({x}, {y});
    var moves = true;
    for (var y = 0; y <= {}; y += 2) {{
        // At the bottom the second one may be missing.
        if place.y + y >= linked_size().y {{ continue; }}
        for (var x = 0; x <= {}; x++) {{
            moves = moves && linked(place + vec2(x, y)) == 4.0;
        }}
    }}
    return select(i32(choices(at)), 4, moves);
}}
",
            if halves.rows { 2 } else { 0 },
            i32::from(halves.columns),
        ));
    } else {
        text.push_str("fn origin(at: vec2<i32>) -> i32 { return i32(choices(at)); }\n");
    }
    text.push_str(
        "
fn pixel(at: vec2<i32>) -> f32 {
    if (at.y & 1) != i32(missing()) { return current(at); }
    switch origin(at) {
        case 1: { return earlier(at); }
        case 2: { return f32(mean(Number(earlier(at)), Number(later(at)))); }
        case 3: { return later(at); }
        case 4: { return new_sample(at); }
        default: { return current(at); }
    }
}
",
    );
    let mut shader = GpuShader::new(text);
    for source in ["current", "earlier", "later", "choices"] {
        shader = shader.source(source);
    }
    if has_guide {
        shader = shader.source("guide");
    }
    if linked.is_some() {
        shader = shader.source("linked");
    }
    shader.number("missing")
}

/// The frames to read.
struct Read<'inputs> {
    current: &'inputs Frame,
    earlier: &'inputs Frame,
    later: &'inputs Frame,
    guide: Option<&'inputs Frame>,
    /// The marks that count, and which bits they are.
    marks: Vec<(&'inputs Frame, u32)>,
    window: Window,
}

/// Where each sample of a plane is from.
struct Origins {
    samples: Vec<Origin>,
    width: usize,
}

impl Origins {
    fn at(&self, x: usize, y: usize) -> Origin {
        self.samples[y * self.width + x]
    }

    fn widen(&mut self, by: usize) {
        for row in self.samples.chunks_exact_mut(self.width) {
            let moving: Vec<usize> = (0..row.len()).filter(|&x| row[x] == Origin::New).collect();
            for x in moving {
                let end = (x + by + 1).min(row.len());
                row[x.saturating_sub(by)..end].fill(Origin::New);
            }
        }
    }

    /// Lets this plane move wherever all samples of `first` in the same place do.
    fn link(&mut self, first: &Self, halves: Halves, missing: usize) {
        let height = first.samples.len() / first.width;
        for (y, row) in self.samples.chunks_exact_mut(self.width).enumerate() {
            if y % 2 != missing {
                continue;
            }
            let near = if halves.rows {
                // At the bottom the second one may be missing.
                [2 * y - missing, 2 * y - missing + 2].map(|y| Some(y).filter(|&y| y < height))
            } else {
                [Some(y), None]
            };
            for (x, sample) in row.iter_mut().enumerate() {
                let columns = if halves.columns {
                    [2 * x, 2 * x + 1]
                } else {
                    [x; 2]
                };
                let columns = columns.map(|x| x.min(first.width - 1));
                let mut places = near.iter().flatten().flat_map(|&y| columns.map(|x| (x, y)));
                if places.all(|(x, y)| first.at(x, y) == Origin::New) {
                    *sample = Origin::New;
                }
            }
        }
    }
}

impl Weave {
    /// The frames of the marks that frame `n` needs, by their bits.
    fn marked(&self, n: usize) -> impl Iterator<Item = (u32, usize)> {
        let (number, moment) = self.timing.origin(n);
        let window = Window::new(self.rules.length, number, moment);
        let frame_count = self.timing.input.frame_count;
        (0..self.rules.marks()).filter_map(move |bit| {
            let bit = u32::try_from(bit).ok()?;
            let frame = usize::try_from(window.first + isize::try_from(bit).ok()?).ok()?;
            // The last two have no marks.
            (frame + 2 < frame_count).then_some((bit, frame))
        })
    }

    /// By how many samples of a plane to widen what moves.
    fn widened_by(&self, plane: usize) -> usize {
        let halves = Halves::of(&self.timing.output, plane);
        if halves.columns {
            self.widened_by / 2
        } else {
            self.widened_by
        }
    }

    fn origins<T: Exact>(&self, read: &Read<'_>, plane: usize, missing: usize) -> Result<Origins> {
        let current: Vec<&[T]> = read.current.rows::<T>(plane)?.collect();
        let (height, width) = (current.len(), current[0].len());
        let mut marks = vec![0_u32; width * height];
        for (frame, bit) in &read.marks {
            for (all, found) in marks.chunks_exact_mut(width).zip(frame.rows::<u8>(plane)?) {
                for (all, &found) in all.iter_mut().zip(found) {
                    *all |= u32::from(found) << bit;
                }
            }
        }
        let mut samples = vec![Origin::Current; width * height];
        for y in (missing..height).step_by(2) {
            let row = |distance| rows::mirrored(y, distance, height);
            let near = [-2, -1, 0, 1, 2].map(|distance| current[row(distance)]);
            let [above, own, below] = [-1, 0, 1].map(|distance| {
                let start = row(distance) * width;
                &marks[start..start + width]
            });
            for (x, sample) in samples[y * width..][..width].iter_mut().enumerate() {
                let found = if self.rules.detects_motion {
                    self.rules.origin(read.window, above[x], own[x], below[x])
                } else {
                    Origin::New
                };
                let stays =
                    found == Origin::New && !self.rules.is_combed(near.map(|row| row[x].level()));
                *sample = if stays { Origin::Current } else { found };
            }
        }
        let mut origins = Origins { samples, width };
        origins.widen(self.widened_by(plane));
        Ok(origins)
    }

    fn make<T: Exact>(&self, read: &Read<'_>, missing: usize, output: &mut FrameMut) -> Result<()> {
        let most = self.timing.output.sample.max_value().unwrap_or(u16::MAX);
        let mut first = None;
        for plane in 0..self.timing.output.plane_count() {
            let mut origins = self.origins::<T>(read, plane, missing)?;
            if let Some(first) = first.as_ref().filter(|_| self.links_planes) {
                origins.link(first, Halves::of(&self.timing.output, plane), missing);
            }
            let current: Vec<&[T]> = read.current.rows::<T>(plane)?.collect();
            let earlier: Vec<&[T]> = read.earlier.rows::<T>(plane)?.collect();
            let later: Vec<&[T]> = read.later.rows::<T>(plane)?.collect();
            let guide = read.guide.map(|frame| frame.rows::<T>(plane)).transpose()?;
            let guide: Option<Vec<&[T]>> = guide.map(Iterator::collect);
            let height = current.len();
            for (y, row) in output.rows_mut::<T>(plane)?.enumerate() {
                row.copy_from_slice(current[y]);
                if y % 2 != missing {
                    continue;
                }
                let near = [-3, -1, 1, 3].map(|far| current[rows::mirrored(y, far, height)]);
                for (x, sample) in row.iter_mut().enumerate() {
                    let made = match origins.at(x, y) {
                        Origin::Current => continue,
                        Origin::Earlier => earlier[y][x].number(),
                        Origin::Later => later[y][x].number(),
                        Origin::Mean => earlier[y][x].number().mean(later[y][x].number()),
                        Origin::New => {
                            let [far_above, above, below, far_below] =
                                near.map(|row| row[x].number());
                            if let Some(guide) = &guide {
                                guide[y][x].number()
                            } else if y < 3 || y + 3 >= height {
                                above.mean(below)
                            } else {
                                T::Number::cubic(above + below, far_above + far_below)
                            }
                        }
                    };
                    *sample = T::from_number(made, most);
                }
            }
            if plane == 0 {
                first = Some(origins);
            }
        }
        Ok(())
    }
}

impl Filter for Weave {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.timing.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let (number, _) = self.timing.origin(n);
        for offset in -1..=1 {
            requests.frame_clamped(0, number, offset);
        }
        if let Some(still) = self.still_input {
            for (_, frame) in self.marked(n) {
                requests.frame(still, frame);
            }
        }
        if let Some(guide) = self.guide_input {
            requests.frame(guide, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, self.timing.origin(n).0)?;
        let task = self.timing.task(n, current.properties())?;
        let Some(missing) = task.missing else {
            return Ok(current.with_properties(task.properties));
        };
        let colour = current.properties().colour;
        // Frames of other colours cannot help, just like missing ones.
        let near = |offset| -> Result<&Frame> {
            let found = inputs.get_clamped(0, task.number, offset)?;
            let is_usable = found.properties().colour == colour;
            Ok(if is_usable { found } else { current })
        };
        let (earlier, later) = match task.moment {
            Moment::First => (near(-1)?, current),
            Moment::Second => (current, near(1)?),
        };
        let mut marks = Vec::with_capacity(self.rules.marks());
        if let Some(still) = self.still_input {
            for (bit, frame) in self.marked(n) {
                let found = inputs.get(still, frame)?;
                if found.properties().colour == colour {
                    marks.push((found, bit));
                }
            }
        }
        let guide = self
            .guide_input
            .map(|input| inputs.get(input, n))
            .transpose()?;
        let read = Read {
            current,
            earlier,
            later,
            guide,
            marks,
            window: Window::new(self.rules.length, task.number, task.moment),
        };
        let mut output = context.new_frame_like(current);
        *output.properties_mut() = task.properties;
        match self.timing.output.sample {
            SampleFormat::U8 => self.make::<u8>(&read, missing, &mut output)?,
            SampleFormat::F32 => self.make::<f32>(&read, missing, &mut output)?,
            _ => self.make::<u16>(&read, missing, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Weave {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, self.timing.origin(n).0)?;
        let task = self.timing.task(n, current.properties())?;
        let Some(missing) = task.missing else {
            return Ok(GpuWork::same(&current, task.properties));
        };
        let colour = current.properties().colour;
        let near = |offset| -> Result<_> {
            let found = inputs.get_clamped(0, task.number, offset)?;
            let is_usable = found.properties().colour == colour;
            Ok(if is_usable { found } else { current.clone() })
        };
        let (earlier, later) = match task.moment {
            Moment::First => (near(-1)?, current.clone()),
            Moment::Second => (current.clone(), near(1)?),
        };
        let mut marks = vec![None; self.rules.marks()];
        if let Some(still) = self.still_input {
            for (bit, frame) in self.marked(n) {
                let found = inputs.get(still, frame)?;
                if found.properties().colour == colour {
                    marks[bit as usize] = Some(found);
                }
            }
        }
        let guide = self
            .guide_input
            .map(|input| inputs.get(input, n))
            .transpose()?;
        let window = Window::new(self.rules.length, task.number, task.moment);
        let missing = missing as f32;
        let mut work = GpuWork::new(task.properties);
        let mut first: Option<GpuPicture> = None;
        for plane in 0..self.timing.output.plane_count() {
            let size = self
                .timing
                .output
                .plane_size(plane)
                .expect("the plane exists");
            let own = current.plane(plane);
            // Without motion the shader does not look at the marks.
            let mut collected = own.clone();
            if self.rules.detects_motion {
                collected = work.scratch(size.width, size.height);
                let mut pass = GpuPass::new(&self.collected, &collected);
                for marks in &marks {
                    pass = match marks {
                        Some(marks) => pass.read(&marks.plane(plane)).number(1.0),
                        None => pass.read(&own).number(0.0),
                    };
                }
                work.run(pass);
            }
            let mut choices = work.scratch(size.width, size.height);
            let mut pass = GpuPass::new(&self.choices, &choices)
                .read(&collected)
                .read(&own);
            pass = pass.number(missing);
            for number in window.numbers() {
                pass = pass.number(number);
            }
            work.run(pass);
            let widened_by = self.widened_by(plane);
            if widened_by > 0 {
                let widened = work.scratch(size.width, size.height);
                let pass = GpuPass::new(&self.widened, &widened).read(&choices);
                work.run(pass.number(missing).number(widened_by as f32));
                choices = widened;
            }
            let shader = if plane == 0 {
                &self.first
            } else {
                &self.others
            };
            let mut pass = GpuPass::new(shader, &GpuWork::output(plane)).read(&own);
            for picture in [&earlier.plane(plane), &later.plane(plane), &choices] {
                pass = pass.read(picture);
            }
            if let Some(guide) = &guide {
                pass = pass.read(&guide.plane(plane));
            }
            if let Some(first) = first.as_ref().filter(|_| self.links_planes) {
                pass = pass.read(first);
            }
            work.run(pass.number(missing));
            first.get_or_insert(choices);
        }
        Ok(work)
    }
}

//! What all filters here have in common: a rule that makes one sample from the
//! samples around it.

use std::collections::BTreeSet;
use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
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
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::near::Near;
use crate::near::Samples;

/// Leaves samples near the edges alone, and has `made` make the others.
const PIXEL: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let last = target_size() - 1 - MARGIN;
    if any(at < MARGIN) || any(at > last) {
        return frame0(at);
    }
    return made(at);
}
";

/// How to make a sample. The two versions have to agree.
pub(crate) trait Rule: Send + Sync + 'static {
    /// Makes one sample on the CPU. Integer formats are rounded afterwards.
    fn made(&self, near: &Near<'_>) -> f32;

    /// The same as a WGSL function `made(at: vec2<i32>) -> f32`. It reads the
    /// sources as `frame0`, `frame1` and so on, and has the constant
    /// `IS_INTEGER`.
    fn text(&self) -> String;

    /// What the shader reads as `table`.
    fn table(&self) -> Option<Arc<[f32]>> {
        None
    }

    /// Makes a row on the CPU. `near` starts at its first sample.
    fn make_row(&self, near: &mut Near<'_>, row: &mut [f32]) {
        for sample in row {
            *sample = self.made(near);
            near.x += 1;
        }
    }
}

/// A frame that a rule reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SourceFrame {
    pub input: usize,
    /// How many frames later than the one being made.
    pub offset: isize,
}

impl SourceFrame {
    pub(crate) const CURRENT: Self = Self {
        input: 0,
        offset: 0,
    };

    /// Another frame of the first clip.
    pub(crate) fn later(offset: isize) -> Self {
        Self { input: 0, offset }
    }
}

/// Rows and columns at the edges that stay as they are.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Margin {
    pub columns: usize,
    pub rows: usize,
}

/// Whether a rule reads other rows than the sample's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rows {
    /// It does, so an interlaced frame is refused.
    Mixed,
    /// It does not, or is made for interlaced frames.
    Apart,
}

/// What happens to a frame if one that it needs is missing or cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Incomplete {
    /// The current frame of the same clip takes its place.
    UsesCurrent,
    /// The frame stays as it is.
    StaysAsItIs,
}

/// What a filter is made of.
pub(crate) struct Parts {
    pub name: &'static str,
    /// What the clips after the first are called in errors.
    pub others: &'static [&'static str],
    /// The first has to be [`SourceFrame::CURRENT`]. With a frame of another
    /// clip, the first clip's frame at that place and the other's current one
    /// have to be there too.
    pub sources: Vec<SourceFrame>,
    pub margin: Margin,
    pub rows: Rows,
    /// One for each plane. `None` leaves the plane as it is.
    pub rules: Vec<Option<Box<dyn Rule>>>,
}

struct PlaneRule {
    rule: Box<dyn Rule>,
    shader: GpuShader,
    table: Option<Arc<[f32]>>,
}

struct PointFilter {
    name: &'static str,
    others: &'static [&'static str],
    output: ClipInfo,
    sources: Vec<SourceFrame>,
    margin: Margin,
    rows: Rows,
    rules: Vec<Option<PlaneRule>>,
    copy: GpuShader,
    incomplete: Incomplete,
}

/// Adds a filter to the first of `clips`. The others need its format, size and
/// length.
pub(crate) fn apply(clips: Vec<Clip>, parts: Parts) -> Result<Clip> {
    add(clips, parts, Incomplete::UsesCurrent)
}

/// The same for a filter that leaves frames as they are if one that they need is missing or cannot be
/// used, as at the ends of a clip.
pub(crate) fn apply_where_complete(clips: Vec<Clip>, parts: Parts) -> Result<Clip> {
    add(clips, parts, Incomplete::StaysAsItIs)
}

fn add(clips: Vec<Clip>, parts: Parts, incomplete: Incomplete) -> Result<Clip> {
    let output = clips[0].info().clone();
    for (clip, name) in clips[1..].iter().zip(parts.others) {
        let info = clip.info();
        if info.shape() != output.shape() || info.frame_count != output.frame_count {
            return Err(Error::InvalidArgument {
                filter: parts.name,
                argument: name,
                reason: "it needs the format, size and length of the filtered clip".to_owned(),
            });
        }
    }
    let mut rules = Vec::with_capacity(parts.rules.len());
    for rule in parts.rules {
        rules.push(rule.map(|rule| PlaneRule {
            shader: shader(rule.as_ref(), &parts.sources, parts.margin, output.sample),
            table: rule.table(),
            rule,
        }));
    }
    let filter = PointFilter {
        name: parts.name,
        others: parts.others,
        output,
        sources: parts.sources,
        margin: parts.margin,
        rows: parts.rows,
        rules,
        copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return frame0(at); }")
            .source("frame0"),
        incomplete,
    };
    Ok(Clip::from_filter(clips, filter))
}

fn shader(
    rule: &dyn Rule,
    sources: &[SourceFrame],
    margin: Margin,
    sample: SampleFormat,
) -> GpuShader {
    let mut shader = GpuShader::new(format!(
        "const MARGIN = vec2<i32>({}, {});\nconst IS_INTEGER = {};\n{}{PIXEL}",
        margin.columns,
        margin.rows,
        sample != SampleFormat::F32,
        rule.text(),
    ));
    for number in 0..sources.len() {
        shader = shader.source(&format!("frame{number}"));
    }
    if rule.table().is_some() {
        shader = shader.table("table");
    }
    shader
}

/// Whether `plane` holds colour differences.
pub(crate) fn is_chroma(info: &ClipInfo, plane: usize) -> bool {
    plane > 0 && info.layout != PlaneLayout::Rgb
}

/// One step of 8-bit video, in numbers of the sample format.
pub(crate) fn step(sample: SampleFormat) -> f32 {
    f32::from(sample.max_value().unwrap_or(1)) / 255.0
}

fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

impl PointFilter {
    /// The number of the frame to read for a source, if there is one.
    fn number(&self, n: usize, source: SourceFrame) -> Option<usize> {
        n.checked_add_signed(source.offset)
            .filter(|&number| number < self.output.frame_count)
    }

    /// Refuses a frame of a clip whose rows must not be mixed.
    fn check(&self, input: usize, properties: &FrameProperties) -> Result<()> {
        if self.rows == Rows::Mixed && is_interlaced(properties) {
            let reason = "it is interlaced, so rows of two moments would be mixed";
            return Err(self.invalid(input, reason));
        }
        Ok(())
    }

    /// Whether a source can be used for the frame with the properties
    /// `current`. The current frame of its clip takes its place otherwise.
    /// `beside` are those of the first clip's frame with the same number.
    ///
    /// # Errors
    /// If it is of another clip and is interlaced, or has other colours than
    /// the first clip there.
    fn is_usable(
        &self,
        source: SourceFrame,
        found: &FrameProperties,
        beside: &FrameProperties,
        current: &FrameProperties,
    ) -> Result<bool> {
        if source.input > 0 {
            self.check(source.input, found)?;
            if found.colour != beside.colour {
                return Err(self.invalid(source.input, "the two clips state different colours"));
            }
        }
        Ok(found.colour == current.colour)
    }

    fn invalid(&self, input: usize, reason: &str) -> Error {
        Error::InvalidArgument {
            filter: self.name,
            argument: match input {
                0 => "clip",
                _ => self.others[input - 1],
            },
            reason: reason.to_owned(),
        }
    }

    fn make<T: Sample>(
        &self,
        frames: &[&Frame],
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        for (plane, rule) in self.rules.iter().enumerate() {
            let Some(PlaneRule { rule, .. }) = rule else {
                for (to, from) in output
                    .rows_mut::<T>(plane)?
                    .zip(frames[0].rows::<T>(plane)?)
                {
                    to.copy_from_slice(from);
                }
                continue;
            };
            let mut planes = Vec::with_capacity(frames.len());
            for frame in frames {
                planes.push(Samples::read(frame, plane)?);
            }
            let size = self.output.plane_size(plane).expect("the plane exists");
            let Margin { columns, rows } = self.margin;
            let mut made = vec![0.0; size.width.saturating_sub(2 * columns)];
            let from_rows = frames[0].rows::<T>(plane)?;
            for (y, (to, from)) in output.rows_mut::<T>(plane)?.zip(from_rows).enumerate() {
                to.copy_from_slice(from);
                if y < rows || y + rows >= size.height {
                    continue;
                }
                let mut near = Near {
                    planes: &planes,
                    x: columns,
                    y,
                };
                rule.make_row(&mut near, &mut made);
                for (to, made) in to.iter_mut().skip(columns).zip(&made) {
                    *to = to_sample(*made);
                }
            }
        }
        Ok(())
    }
}

impl Filter for PointFilter {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let mut wanted = BTreeSet::new();
        for &source in &self.sources {
            if let Some(number) = self.number(n, source) {
                wanted.insert((source.input, number));
            }
        }
        for (input, number) in wanted {
            requests.frame(input, number);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let current = inputs.get(0, n)?;
        self.check(0, current.properties())?;
        let mut frames = Vec::with_capacity(self.sources.len());
        let mut is_complete = true;
        for &source in &self.sources {
            let mut chosen = None;
            if let Some(number) = self.number(n, source) {
                let found = inputs.get(source.input, number)?;
                let beside = inputs.get(0, number)?;
                if self.is_usable(
                    source,
                    found.properties(),
                    beside.properties(),
                    current.properties(),
                )? {
                    chosen = Some(found);
                }
            }
            is_complete &= chosen.is_some();
            frames.push(match chosen {
                Some(found) => found,
                None => inputs.get(source.input, n)?,
            });
        }
        if !is_complete && self.incomplete == Incomplete::StaysAsItIs {
            return Ok(current.clone());
        }
        let mut output = context.new_frame_like(current);
        // `as` holds numbers to the range of the type.
        match self.output.sample {
            SampleFormat::U8 => self.make::<u8>(&frames, &mut output, |made| (made + 0.5) as u8)?,
            SampleFormat::F32 => self.make::<f32>(&frames, &mut output, |made| made)?,
            sample => {
                let most = sample.max_value().unwrap_or(u16::MAX);
                self.make::<u16>(&frames, &mut output, |made| ((made + 0.5) as u16).min(most))?;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for PointFilter {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let current = inputs.get(0, n)?;
        self.check(0, current.properties())?;
        let mut frames = Vec::with_capacity(self.sources.len());
        let mut is_complete = true;
        for &source in &self.sources {
            let mut chosen = None;
            if let Some(number) = self.number(n, source) {
                let found = inputs.get(source.input, number)?;
                let beside = inputs.get(0, number)?;
                if self.is_usable(
                    source,
                    found.properties(),
                    beside.properties(),
                    current.properties(),
                )? {
                    chosen = Some(found);
                }
            }
            is_complete &= chosen.is_some();
            frames.push(match chosen {
                Some(found) => found,
                None => inputs.get(source.input, n)?,
            });
        }
        let is_made = is_complete || self.incomplete == Incomplete::UsesCurrent;
        let mut work = GpuWork::new(current.properties().clone());
        for (plane, rule) in self.rules.iter().enumerate() {
            let target = GpuWork::output(plane);
            let rule = rule.as_ref().filter(|_| is_made);
            let Some(rule) = rule else {
                work.run(GpuPass::new(&self.copy, &target).read(&current.plane(plane)));
                continue;
            };
            let mut pass = GpuPass::new(&rule.shader, &target);
            for frame in &frames {
                pass = pass.read(&frame.plane(plane));
            }
            if let Some(table) = &rule.table {
                pass = pass.table(table);
            }
            work.run(pass);
        }
        Ok(work)
    }
}

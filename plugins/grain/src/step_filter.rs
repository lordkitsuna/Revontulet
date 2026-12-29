//! What the filters here have in common: steps that each make one picture from
//! others, sample by sample.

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
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneSize;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::near::Near;
use crate::near::Samples;

/// How to make a sample. The two versions have to agree.
pub(crate) trait Rule: Send + Sync + 'static {
    /// Makes one sample on the CPU. Samples of integer formats are rounded when
    /// they reach the output, not between steps.
    fn made(&self, near: &Near<'_>) -> f32;

    /// The same as a WGSL function `pixel(at: vec2<i32>) -> f32`. It reads the
    /// sources as `source0`, `source1` and so on, the numbers as `number0` and
    /// so on.
    fn text(&self) -> String;

    /// How many numbers there are.
    fn number_count(&self) -> usize {
        0
    }

    /// Numbers that depend on the frame's place in the clip.
    fn numbers(&self, _n: usize) -> Vec<f32> {
        Vec::new()
    }

    /// Numbers that never change. The shader reads them as `table(index)`.
    fn table(&self) -> Option<Arc<[f32]>> {
        None
    }

    /// Makes a whole picture on the CPU.
    fn make(&self, near: &mut Near<'_>, size: PlaneSize) -> Samples {
        let mut samples = Vec::with_capacity(size.width * size.height);
        for y in 0..size.height {
            for x in 0..size.width {
                near.x = x;
                near.y = y;
                samples.push(self.made(near));
            }
        }
        Samples { samples, size }
    }
}

/// A picture that a step reads.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Source {
    /// A plane of the input.
    Plane(usize),
    /// One of [`Parts::scratch`].
    Scratch(usize),
}

/// The picture that a step makes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Target {
    /// A plane of the output.
    Plane(usize),
    /// One of [`Parts::scratch`], which may have been used before.
    Scratch(usize),
}

pub(crate) struct Step {
    pub rule: Box<dyn Rule>,
    pub sources: Vec<Source>,
    pub target: Target,
}

/// What a filter is made of. Planes that no step makes stay as they are.
pub(crate) struct Parts {
    pub name: &'static str,
    pub output: ClipInfo,
    /// Whether rows of two moments may not meet.
    pub refuses_interlaced: bool,
    /// Sizes of the pictures between steps.
    pub scratch: Vec<PlaneSize>,
    pub steps: Vec<Step>,
}

struct StepFilter {
    parts: Parts,
    /// One for each step.
    shaders: Vec<GpuShader>,
    copy: GpuShader,
    /// Planes that no step makes.
    kept: Vec<usize>,
}

pub(crate) fn apply(clip: Clip, parts: Parts) -> Clip {
    let is_made = |plane: usize| {
        let mut steps = parts.steps.iter();
        steps.any(|step| matches!(step.target, Target::Plane(made) if made == plane))
    };
    let kept = (0..parts.output.plane_count())
        .filter(|&plane| !is_made(plane))
        .collect();
    let filter = StepFilter {
        shaders: parts.steps.iter().map(shader).collect(),
        copy: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return source0(at); }")
            .source("source0"),
        kept,
        parts,
    };
    Clip::from_filter(vec![clip], filter)
}

fn shader(step: &Step) -> GpuShader {
    let mut shader = GpuShader::new(step.rule.text());
    for number in 0..step.sources.len() {
        shader = shader.source(&format!("source{number}"));
    }
    for number in 0..step.rule.number_count() {
        shader = shader.number(&format!("number{number}"));
    }
    if step.rule.table().is_some() {
        shader = shader.table("table");
    }
    shader
}

impl StepFilter {
    fn check(&self, properties: &FrameProperties) -> Result<()> {
        let is_interlaced = matches!(
            properties.field_order,
            FieldOrder::TopFirst | FieldOrder::BottomFirst
        );
        if is_interlaced && self.parts.refuses_interlaced {
            return Err(Error::InvalidArgument {
                filter: self.parts.name,
                argument: "clip",
                reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
            });
        }
        Ok(())
    }

    fn make<T: Sample>(
        &self,
        n: usize,
        input: &Frame,
        output: &mut FrameMut,
        to_sample: impl Fn(f32) -> T,
    ) -> Result<()> {
        for &plane in &self.kept {
            for (to, from) in output.rows_mut::<T>(plane)?.zip(input.rows::<T>(plane)?) {
                to.copy_from_slice(from);
            }
        }
        let mut planes = Vec::with_capacity(input.shape().layout.plane_count());
        for plane in 0..input.shape().layout.plane_count() {
            let is_read = self.parts.steps.iter().any(|step| {
                let mut sources = step.sources.iter();
                sources.any(|source| matches!(source, Source::Plane(read) if *read == plane))
            });
            planes.push(if is_read {
                Some(Samples::read(input, plane)?)
            } else {
                None
            });
        }
        let mut scratch: Vec<Option<Samples>> = Vec::new();
        scratch.resize_with(self.parts.scratch.len(), || None);
        for step in &self.parts.steps {
            let numbers = step.rule.numbers(n);
            let table = step.rule.table();
            let mut sources = Vec::with_capacity(step.sources.len());
            for source in &step.sources {
                sources.push(match *source {
                    Source::Plane(plane) => {
                        let read = planes[plane].as_ref();
                        read.expect("planes that a step names were read")
                    }
                    Source::Scratch(number) => {
                        let made = scratch[number].as_ref();
                        made.expect("an earlier step has made it")
                    }
                });
            }
            let size = match step.target {
                Target::Plane(plane) => {
                    let size = self.parts.output.plane_size(plane);
                    size.expect("steps make planes that exist")
                }
                Target::Scratch(number) => self.parts.scratch[number],
            };
            let mut near = Near {
                sources,
                numbers: &numbers,
                table: table.as_deref().unwrap_or_default(),
                x: 0,
                y: 0,
            };
            let made = step.rule.make(&mut near, size);
            match step.target {
                Target::Scratch(number) => scratch[number] = Some(made),
                Target::Plane(plane) => {
                    let made_rows = made.samples.chunks_exact(size.width);
                    for (to, made) in output.rows_mut::<T>(plane)?.zip(made_rows) {
                        for (to, made) in to.iter_mut().zip(made) {
                            *to = to_sample(*made);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

impl Filter for StepFilter {
    fn name(&self) -> &'static str {
        self.parts.name
    }

    fn output(&self) -> &ClipInfo {
        &self.parts.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, n)?;
        self.check(input.properties())?;
        let mut output = context.new_frame_like(input);
        // `as` holds numbers to the range of the type.
        match self.parts.output.sample {
            SampleFormat::U8 => {
                self.make::<u8>(n, input, &mut output, |made| (made + 0.5) as u8)?
            }
            SampleFormat::F32 => self.make::<f32>(n, input, &mut output, |made| made)?,
            sample => {
                let most = sample.max_value().unwrap_or(u16::MAX);
                self.make::<u16>(n, input, &mut output, |made| {
                    ((made + 0.5) as u16).min(most)
                })?;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for StepFilter {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let input = inputs.get(0, n)?;
        self.check(input.properties())?;
        let mut work = GpuWork::new(input.properties().clone());
        let mut scratch: Vec<GpuPicture> = Vec::with_capacity(self.parts.scratch.len());
        for size in &self.parts.scratch {
            scratch.push(work.scratch(size.width, size.height));
        }
        for &plane in &self.kept {
            let pass = GpuPass::new(&self.copy, &GpuWork::output(plane));
            work.run(pass.read(&input.plane(plane)));
        }
        for (step, shader) in self.parts.steps.iter().zip(&self.shaders) {
            let mut pass = match step.target {
                Target::Plane(plane) => GpuPass::new(shader, &GpuWork::output(plane)),
                Target::Scratch(number) => GpuPass::new(shader, &scratch[number]),
            };
            for source in &step.sources {
                pass = match *source {
                    Source::Plane(plane) => pass.read(&input.plane(plane)),
                    Source::Scratch(number) => pass.read(&scratch[number]),
                };
            }
            for number in step.rule.numbers(n) {
                pass = pass.number(number);
            }
            if let Some(table) = step.rule.table() {
                pass = pass.table(&table);
            }
            work.run(pass);
        }
        Ok(work)
    }
}

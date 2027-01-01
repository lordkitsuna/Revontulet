//! The filter that converts frames.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourDescription;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::Conversion;
use crate::Dither;
use crate::chroma_grid::Grid;
use crate::convert::colour_plan;
use crate::convert::colour_plan::ChromaMove;
use crate::convert::colour_plan::ColourPlan;
use crate::convert::colour_plan::NAME;
use crate::convert::colour_step::ColourStep;
use crate::convert::gpu_converter;
use crate::gpu_resampler::Scale;
use crate::plane_rows;
use crate::plane_rows::Coding;
use crate::plane_rows::PlaneKind;
use crate::remembered::Remembered;
use crate::resampler;
use crate::resampler::Plane;
use crate::resampler::PlaneSource;
use crate::resampler::PlaneWeights;
use crate::resampler::Resampler;
use crate::resize;

/// For planes whose samples stay where they are: any grid will do, as long as it
/// is the same twice.
const IN_PLACE: ChromaMove = ChromaMove {
    from: Grid::LUMA,
    to: Grid::LUMA,
};

pub(crate) fn convert(clip: Clip, conversion: &Conversion) -> Result<Clip> {
    conversion.chroma_kernel.check(NAME, "chroma_kernel")?;
    let input = clip.info().shape();
    let mut output = clip.info().clone();
    output.sample = conversion.sample.unwrap_or(input.sample);
    output.layout = conversion.layout.unwrap_or(input.layout);
    colour_plan::check(input, output.shape(), conversion.colour)?;
    let filter = Convert {
        input,
        output,
        conversion: conversion.clone(),
        job: Remembered::default(),
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

struct Convert {
    input: FrameShape,
    output: ClipInfo,
    conversion: Conversion,
    /// By the colours that a frame states, and whether it is interlaced.
    job: Remembered<(ColourDescription, bool), Job>,
}

impl Convert {
    /// Decides how to convert a frame with these properties.
    fn job(&self, properties: &FrameProperties) -> Result<Arc<Job>> {
        let (stated, is_interlaced) = (properties.colour, resize::is_interlaced(properties));
        self.job.get((stated, is_interlaced), || {
            let output = self.output.shape();
            let plan = ColourPlan::try_new(self.input, output, stated, self.conversion.colour)?;
            Job::try_new(plan, self.input, output, &self.conversion, is_interlaced)
        })
    }
}

impl Filter for Convert {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(0, n)?;
        let job = self.job(frame.properties())?;
        let mut properties = frame.properties().clone();
        properties.colour = job.plan.colour;
        if job.keeps_samples() {
            return Ok(frame.with_properties(properties));
        }
        let mut output = context.new_frame();
        *output.properties_mut() = properties;
        match &job.plan.step {
            Some(step) => job.with_step(step, frame, &mut output)?,
            None => job.by_plane(frame, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Convert {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        let job = self.job(frame.properties())?;
        let mut properties = frame.properties().clone();
        properties.colour = job.plan.colour;
        if job.keeps_samples() {
            return Ok(GpuWork::same(&frame, properties));
        }
        Ok(gpu_converter::work(&job, &frame, properties))
    }
}

/// The conversion of all frames that state the same.
pub(crate) struct Job {
    pub plan: ColourPlan,
    pub input: FrameShape,
    pub output: FrameShape,
    pub dither: Dither,
    /// Brings chroma to the size of luma for the step. `None` if there is no step or no chroma.
    pub up: Option<Scale>,
    /// From the input, or from the step, to the first plane of the output.
    luma: Scale,
    /// The same for all other planes.
    chroma: Scale,
    /// The plan's step for the GPU.
    pub step_shader: Option<GpuShader>,
}

impl Job {
    fn try_new(
        plan: ColourPlan,
        input: FrameShape,
        output: FrameShape,
        conversion: &Conversion,
        is_interlaced: bool,
    ) -> Result<Self> {
        let scale = |from, to| {
            let weights = PlaneWeights::new(conversion.chroma_kernel, from, to);
            if !weights.down.is_identity() && is_interlaced {
                return Err(colour_plan::invalid(
                    "clip",
                    "it is interlaced: scaling its chroma rows would mix two moments".to_owned(),
                ));
            }
            Ok(Scale::from(weights))
        };
        let ChromaMove { from, to } = plan.chroma_move.unwrap_or(IN_PLACE);
        let full = Plane::new(input, 0, Grid::LUMA);
        let has_chroma = input.layout != PlaneLayout::Grey;
        let is_step = plan.step.is_some();
        let luma = scale(full, Plane::new(output, 0, Grid::LUMA))?;
        // Grey has no chroma to scale, and the output's is filled.
        let chroma = if output.layout == PlaneLayout::Grey || !(has_chroma || is_step) {
            scale(full, full)?
        } else {
            let source = if is_step {
                full
            } else {
                Plane::new(input, 1, from)
            };
            scale(source, Plane::new(output, 1, to))?
        };
        let up = (is_step && has_chroma).then(|| scale(Plane::new(input, 1, from), full));
        let step_shader = plan
            .step
            .as_ref()
            .map(|step| gpu_converter::step_shader(step, input.layout.plane_count()));
        Ok(Self {
            up: up.transpose()?,
            luma,
            chroma,
            step_shader,
            plan,
            input,
            output,
            dither: conversion.dither,
        })
    }

    /// How to scale what becomes a plane of the output.
    pub(crate) fn scale(&self, plane: usize) -> &Scale {
        if plane == 0 { &self.luma } else { &self.chroma }
    }

    fn keeps_samples(&self) -> bool {
        self.input == self.output
            && self.plan.input_range == self.plan.output_range
            && self.plan.chroma_move.is_none()
            && self.plan.step.is_none()
    }

    /// Converts plane by plane, as the colours stay the same.
    fn by_plane(&self, frame: &Frame, output: &mut FrameMut) -> Result<()> {
        let input = self.input;
        for number in 0..self.output.layout.plane_count() {
            if input.layout == PlaneLayout::Grey && number > 0 {
                let size = Plane::new(self.output, number, Grid::LUMA).size;
                let neutral = vec![0.0; size.width];
                for y in 0..size.height {
                    self.write(output, number, y, &neutral)?;
                }
                continue;
            }
            let weights = &self.scale(number).weights;
            let source = PlaneSource {
                frame,
                plane: number,
                coding: self.input_coding(number),
            };
            let coding = self.output_coding(number);
            let dither = |y| self.dither.row(self.output.sample, y);
            resampler::resample_plane(source, weights, output, coding, dither)?;
        }
        Ok(())
    }

    /// Converts row by row, with chroma brought to full resolution between.
    fn with_step(&self, step: &ColourStep, frame: &Frame, output: &mut FrameMut) -> Result<()> {
        let input = self.input;
        let full = Plane::new(input, 0, Grid::LUMA);
        let chroma_planes = 1..self.output.layout.plane_count();
        let mut read_chroma = Vec::new();
        if let Some(Scale { weights, .. }) = &self.up {
            read_chroma = vec![ChromaReader::new(weights), ChromaReader::new(weights)];
        }
        let mut write_chroma = Vec::new();
        let mut made = Vec::new();
        if !chroma_planes.is_empty() {
            let weights = &self.scale(1).weights;
            made = vec![0.0; weights.across.output_count()];
            write_chroma = vec![Resampler::new(weights), Resampler::new(weights)];
        }

        let mut rows = [(); 3].map(|()| vec![0.0; full.size.width]);
        for y in 0..full.size.height {
            plane_rows::read(frame, 0, y, self.input_coding(0), &mut rows[0])?;
            for (reader, plane) in read_chroma.iter_mut().zip(1..) {
                reader.read(frame, plane, self.input_coding(plane), &mut rows[plane])?;
            }
            if input.layout == PlaneLayout::Grey {
                // The step left the last row's colours there.
                rows[1].fill(0.0);
                rows[2].fill(0.0);
            }
            step.apply(&mut rows);
            self.write(output, 0, y, &rows[0])?;
            for (writer, plane) in write_chroma.iter_mut().zip(1..) {
                writer.take(&rows[plane]);
                while let Some(y) = writer.make(&mut made) {
                    self.write(output, plane, y, &made)?;
                }
            }
        }
        Ok(())
    }

    fn write(&self, output: &mut FrameMut, plane: usize, y: usize, row: &[f32]) -> Result<()> {
        let dither = self.dither.row(self.output.sample, y);
        plane_rows::write(output, plane, y, self.output_coding(plane), &dither, row)
    }

    pub(crate) fn input_coding(&self, plane: usize) -> Coding {
        let kind = kind(self.input, plane);
        Coding::new(self.input.sample, self.plan.input_range, kind)
    }

    pub(crate) fn output_coding(&self, plane: usize) -> Coding {
        let kind = kind(self.output, plane);
        Coding::new(self.output.sample, self.plan.output_range, kind)
    }
}

fn kind(shape: FrameShape, plane: usize) -> PlaneKind {
    if plane == 0 || shape.layout == PlaneLayout::Rgb {
        PlaneKind::Light
    } else {
        PlaneKind::Chroma
    }
}

/// Reads one chroma plane at the resolution of luma.
struct ChromaReader<'weights> {
    resampler: Resampler<'weights>,
    /// Input rows read so far.
    read: usize,
    input: Vec<f32>,
}

impl<'weights> ChromaReader<'weights> {
    fn new(weights: &'weights PlaneWeights) -> Self {
        Self {
            resampler: Resampler::new(weights),
            read: 0,
            input: vec![0.0; weights.across.input_count()],
        }
    }

    /// Reads the next row.
    fn read(&mut self, frame: &Frame, plane: usize, coding: Coding, row: &mut [f32]) -> Result<()> {
        while self.resampler.make(row).is_none() {
            plane_rows::read(frame, plane, self.read, coding, &mut self.input)?;
            self.read += 1;
            self.resampler.take(&self.input);
        }
        Ok(())
    }
}

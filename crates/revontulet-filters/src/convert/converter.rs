//! The filter that converts frames.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::Conversion;
use crate::chroma_grid::Grid;
use crate::convert::colour_plan;
use crate::convert::colour_plan::ChromaMove;
use crate::convert::colour_plan::ColourPlan;
use crate::convert::colour_plan::NAME;
use crate::convert::colour_step::ColourStep;
use crate::convert::gpu_converter;
use crate::plane_rows;
use crate::plane_rows::Coding;
use crate::plane_rows::PlaneKind;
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
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

struct Convert {
    input: FrameShape,
    output: ClipInfo,
    conversion: Conversion,
}

impl Convert {
    /// Decides how to convert a frame with these properties.
    fn job(&self, properties: &FrameProperties) -> Result<Job<'_>> {
        let output = self.output.shape();
        let (stated, wanted) = (properties.colour, self.conversion.colour);
        Ok(Job {
            plan: ColourPlan::try_new(self.input, output, stated, wanted)?,
            input: self.input,
            output,
            is_interlaced: resize::is_interlaced(properties),
            conversion: &self.conversion,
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
        gpu_converter::work(&job, &frame, properties)
    }
}

/// The conversion of one frame.
pub(crate) struct Job<'filter> {
    pub plan: ColourPlan,
    pub input: FrameShape,
    pub output: FrameShape,
    is_interlaced: bool,
    pub conversion: &'filter Conversion,
}

impl Job<'_> {
    fn keeps_samples(&self) -> bool {
        self.input == self.output
            && self.plan.input_range == self.plan.output_range
            && self.plan.chroma_move.is_none()
            && self.plan.step.is_none()
    }

    /// Where the samples of a plane are before and after a conversion without a
    /// step.
    pub(crate) fn plane_move(&self, plane: usize) -> ChromaMove {
        match self.plan.chroma_move {
            Some(chroma_move) if plane > 0 => chroma_move,
            _ => IN_PLACE,
        }
    }

    /// Where chroma samples are before and after a conversion with a step.
    pub(crate) fn chroma_move(&self) -> ChromaMove {
        self.plan.chroma_move.unwrap_or(IN_PLACE)
    }

    /// Converts plane by plane, as the colours stay the same.
    fn by_plane(&self, frame: &Frame, output: &mut FrameMut) -> Result<()> {
        let input = self.input;
        for number in 0..self.output.layout.plane_count() {
            let ChromaMove { from, to } = self.plane_move(number);
            let to = Plane::new(self.output, number, to);
            if input.layout == PlaneLayout::Grey && number > 0 {
                let neutral = vec![0.0; to.size.width];
                for y in 0..to.size.height {
                    self.write(output, number, y, &neutral)?;
                }
                continue;
            }
            let weights = self.weights(Plane::new(input, number, from), to)?;
            let source = PlaneSource {
                frame,
                plane: number,
                coding: self.input_coding(number),
            };
            let coding = self.output_coding(number);
            let dither = |y| self.conversion.dither.row(self.output.sample, y);
            resampler::resample_plane(source, &weights, output, coding, dither)?;
        }
        Ok(())
    }

    /// Converts row by row, with chroma brought to full resolution between.
    fn with_step(&self, step: &ColourStep, frame: &Frame, output: &mut FrameMut) -> Result<()> {
        let input = self.input;
        let ChromaMove { from, to } = self.chroma_move();
        let full = Plane::new(input, 0, Grid::LUMA);
        let chroma_planes = 1..self.output.layout.plane_count();
        let mut read_chroma = Vec::new();
        let up;
        if input.layout != PlaneLayout::Grey {
            up = self.weights(Plane::new(input, 1, from), full)?;
            read_chroma = vec![ChromaReader::new(&up), ChromaReader::new(&up)];
        }
        let mut write_chroma = Vec::new();
        let down;
        let mut made = Vec::new();
        if !chroma_planes.is_empty() {
            let to = Plane::new(self.output, 1, to);
            down = self.weights(full, to)?;
            made = vec![0.0; to.size.width];
            write_chroma = vec![Resampler::new(&down), Resampler::new(&down)];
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
        let dither = self.conversion.dither.row(self.output.sample, y);
        plane_rows::write(output, plane, y, self.output_coding(plane), &dither, row)
    }

    pub(crate) fn weights(&self, from: Plane, to: Plane) -> Result<PlaneWeights> {
        let weights = PlaneWeights::new(self.conversion.chroma_kernel, from, to);
        if !weights.down.is_identity() && self.is_interlaced {
            return Err(colour_plan::invalid(
                "clip",
                "it is interlaced: scaling its chroma rows would mix two moments".to_owned(),
            ));
        }
        Ok(weights)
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

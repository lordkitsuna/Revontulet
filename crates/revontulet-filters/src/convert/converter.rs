//! The filter that converts frames.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameShape;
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
        conversion: *conversion,
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

struct Convert {
    input: FrameShape,
    output: ClipInfo,
    conversion: Conversion,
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
        let shape = self.output.shape();
        let stated = frame.properties().colour;
        let plan = ColourPlan::try_new(self.input, shape, stated, self.conversion.colour)?;
        let mut properties = frame.properties().clone();
        properties.colour = plan.colour;
        let keeps_samples = self.input == shape
            && plan.input_range == plan.output_range
            && plan.chroma_move.is_none()
            && plan.step.is_none();
        if keeps_samples {
            return Ok(frame.with_properties(properties));
        }
        let mut output = context.new_frame();
        *output.properties_mut() = properties;
        let job = Job {
            plan: &plan,
            frame,
            output: shape,
            conversion: &self.conversion,
        };
        match &plan.step {
            Some(step) => job.with_step(step, &mut output)?,
            None => job.by_plane(&mut output)?,
        }
        Ok(output.finish())
    }
}

/// The conversion of one frame.
struct Job<'frame> {
    plan: &'frame ColourPlan,
    frame: &'frame Frame,
    output: FrameShape,
    conversion: &'frame Conversion,
}

impl Job<'_> {
    /// Converts plane by plane, as the colours stay the same.
    fn by_plane(&self, output: &mut FrameMut) -> Result<()> {
        let input = self.frame.shape();
        for number in 0..self.output.layout.plane_count() {
            let ChromaMove { from, to } = match self.plan.chroma_move {
                Some(chroma_move) if number > 0 => chroma_move,
                _ => IN_PLACE,
            };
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
                frame: self.frame,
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
    fn with_step(&self, step: &ColourStep, output: &mut FrameMut) -> Result<()> {
        let input = self.frame.shape();
        let ChromaMove { from, to } = self.plan.chroma_move.unwrap_or(IN_PLACE);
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
            plane_rows::read(self.frame, 0, y, self.input_coding(0), &mut rows[0])?;
            for (reader, plane) in read_chroma.iter_mut().zip(1..) {
                reader.read(
                    self.frame,
                    plane,
                    self.input_coding(plane),
                    &mut rows[plane],
                )?;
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

    fn weights(&self, from: Plane, to: Plane) -> Result<PlaneWeights> {
        let weights = PlaneWeights::new(self.conversion.chroma_kernel, from, to);
        if !weights.down.is_identity() && resize::is_interlaced(self.frame) {
            return Err(colour_plan::invalid(
                "clip",
                "it is interlaced: scaling its chroma rows would mix two moments".to_owned(),
            ));
        }
        Ok(weights)
    }

    fn input_coding(&self, plane: usize) -> Coding {
        let shape = self.frame.shape();
        Coding::new(shape.sample, self.plan.input_range, kind(shape, plane))
    }

    fn output_coding(&self, plane: usize) -> Coding {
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

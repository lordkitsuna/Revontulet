//! Scaling.

use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::ResizeKernel;
use crate::chroma_grid::Grid;
use crate::gpu_resampler;
use crate::gpu_resampler::GpuPlane;
use crate::gpu_resampler::GpuTarget;
use crate::gpu_resampler::Scale;
use crate::plane_rows::Coding;
use crate::remembered::Remembered;
use crate::resampler;
use crate::resampler::PLAIN_ROUNDING;
use crate::resampler::Plane;
use crate::resampler::PlaneSource;
use crate::resampler::PlaneWeights;

const NAME: &str = "resize";

pub(crate) fn resize(
    clip: Clip,
    width: usize,
    height: usize,
    kernel: ResizeKernel,
) -> Result<Clip> {
    kernel.check(NAME, "kernel")?;
    let input = clip.info().shape();
    let mut output = clip.info().clone();
    output.width = width;
    output.height = height;
    output.validate()?;
    let luma = Plane::new(input, 0, Grid::LUMA);
    let weights = PlaneWeights::new(kernel, luma, Plane::new(output.shape(), 0, Grid::LUMA));
    let filter = Resize {
        luma: weights.into(),
        chroma: Remembered::default(),
        input,
        output,
        kernel,
    };
    Ok(Clip::from_filter(vec![clip], filter))
}

struct Resize {
    input: FrameShape,
    output: ClipInfo,
    kernel: ResizeKernel,
    /// For planes of full size.
    luma: Scale,
    /// For smaller ones, by where their samples are.
    chroma: Remembered<Grid, Scale>,
}

/// Whether a frame is known to hold two fields.
pub(crate) fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

fn invalid(reason: &str) -> Error {
    Error::invalid_argument(NAME, "clip", reason)
}

impl Resize {
    fn refuse_interlaced(&self, properties: &FrameProperties) -> Result<()> {
        if self.input.height != self.output.height && is_interlaced(properties) {
            return Err(invalid(
                "it is interlaced: scaling its height would mix two moments",
            ));
        }
        Ok(())
    }

    /// How to scale the chroma planes. `None` if it is the same as for luma.
    fn chroma(&self, properties: &FrameProperties) -> Result<Option<Arc<Scale>>> {
        if self.input.layout.plane_count() == 1 {
            return Ok(None);
        }
        let location = properties.colour.chroma_location;
        let grid = Grid::of_chroma(self.input.layout, location)
            .ok_or_else(|| invalid("its chroma location is not known: state it with set_colour"))?;
        if grid == Grid::LUMA {
            return Ok(None);
        }
        let chroma = self.chroma.get(grid, || {
            let from = Plane::new(self.input, 1, grid);
            let to = Plane::new(self.output.shape(), 1, grid);
            Ok(PlaneWeights::new(self.kernel, from, to).into())
        })?;
        Ok(Some(chroma))
    }
}

impl Filter for Resize {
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
        if self.input == self.output.shape() {
            return Ok(frame.clone());
        }
        self.refuse_interlaced(frame.properties())?;
        let chroma = self.chroma(frame.properties())?;
        let coding = Coding::plain(self.output.sample);
        let mut output = context.new_frame_like(frame);
        let properties = output.properties_mut();
        properties.scale_pixels(self.input, self.output.shape());
        for plane in 0..self.output.plane_count() {
            let scale = match &chroma {
                Some(chroma) if plane > 0 => chroma,
                _ => &self.luma,
            };
            let weights = &scale.weights;
            let source = PlaneSource {
                frame,
                plane,
                coding,
            };
            resampler::resample_plane(source, weights, &mut output, coding, |_| PLAIN_ROUNDING)?;
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Resize {
    fn only_passes_frames_on(&self) -> bool {
        self.input == self.output.shape()
    }

    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        let properties = frame.properties();
        if self.input == self.output.shape() {
            return Ok(GpuWork::same(&frame, properties.clone()));
        }
        self.refuse_interlaced(properties)?;
        let chroma = self.chroma(properties)?;
        let coding = Coding::plain(self.output.sample);
        let dither = gpu_resampler::plain_rounding();
        let mut properties = properties.clone();
        properties.scale_pixels(self.input, self.output.shape());
        let mut work = GpuWork::new(properties);
        for plane in 0..self.output.plane_count() {
            let scale = match &chroma {
                Some(chroma) if plane > 0 => chroma,
                _ => &self.luma,
            };
            let source = GpuPlane {
                picture: &frame.plane(plane),
                component: None,
                coding,
            };
            let target = GpuTarget {
                picture: &GpuWork::output(plane),
                coding,
                dither: &dither,
            };
            gpu_resampler::resample(&mut work, source, &scale.gpu, target);
        }
        Ok(work)
    }
}

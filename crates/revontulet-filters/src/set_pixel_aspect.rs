//! Stating how wide a pixel is shown.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

pub(crate) fn set_pixel_aspect(clip: Clip, aspect: Rational) -> Result<Clip> {
    if aspect.numerator <= 0 || aspect.denominator <= 0 {
        let (width, height) = (aspect.numerator, aspect.denominator);
        let reason = format!("it is {width}/{height}, but both have to be above 0");
        return Err(Error::invalid_argument(
            "set_pixel_aspect",
            "aspect",
            reason,
        ));
    }
    let output = clip.info().clone();
    let aspect = aspect.reduced().unwrap_or(aspect);
    Ok(Clip::from_filter(
        vec![clip],
        SetPixelAspect { output, aspect },
    ))
}

struct SetPixelAspect {
    output: ClipInfo,
    aspect: Rational,
}

impl SetPixelAspect {
    fn properties(&self, source: &FrameProperties) -> FrameProperties {
        let mut properties = source.clone();
        properties.pixel_aspect = Some(self.aspect);
        properties
    }
}

impl Filter for SetPixelAspect {
    fn name(&self) -> &'static str {
        "set_pixel_aspect"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let source = inputs.get(0, n)?;
        Ok(source.with_properties(self.properties(source.properties())))
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for SetPixelAspect {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let source = inputs.get(0, n)?;
        Ok(GpuWork::same(&source, self.properties(source.properties())))
    }

    fn only_passes_frames_on(&self) -> bool {
        true
    }
}

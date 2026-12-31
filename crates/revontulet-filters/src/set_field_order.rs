//! Stating how the rows of frames belong together in time.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

pub(crate) fn set_field_order(clip: Clip, order: FieldOrder) -> Clip {
    let output = clip.info().clone();
    Clip::from_filter(vec![clip], SetFieldOrder { output, order })
}

struct SetFieldOrder {
    output: ClipInfo,
    order: FieldOrder,
}

impl SetFieldOrder {
    fn properties(&self, source: &FrameProperties) -> FrameProperties {
        let mut properties = source.clone();
        properties.field_order = self.order;
        properties
    }
}

impl Filter for SetFieldOrder {
    fn name(&self) -> &'static str {
        "set_field_order"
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

impl GpuFilter for SetFieldOrder {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let source = inputs.get(0, n)?;
        Ok(GpuWork::same(&source, self.properties(source.properties())))
    }

    fn only_passes_frames_on(&self) -> bool {
        true
    }
}

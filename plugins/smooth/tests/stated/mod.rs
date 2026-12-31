//! A clip whose frames state different things.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

/// `clip` with these properties, one set for each frame.
pub(crate) fn stated(clip: Clip, properties: Vec<FrameProperties>) -> Clip {
    let info = clip.info().clone();
    Clip::from_filter(vec![clip], Stated { info, properties })
}

struct Stated {
    info: ClipInfo,
    properties: Vec<FrameProperties>,
}

impl Filter for Stated {
    fn name(&self) -> &'static str {
        "stated"
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        let properties = self.properties[n].clone();
        Ok(inputs.get(0, n)?.with_properties(properties))
    }
}

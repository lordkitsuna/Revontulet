//! Clips whose frames state different things.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;

/// Gives each frame of a clip its own properties.
pub fn with_properties(clip: Clip, properties: Vec<FrameProperties>) -> Clip {
    let info = clip.info().clone();
    Clip::from_filter(vec![clip], Stated { info, properties })
}

/// Gives frames these properties.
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

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame, Error> {
        Ok(inputs
            .get(0, n)?
            .with_properties(self.properties[n].clone()))
    }
}

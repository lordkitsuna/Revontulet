//! Keeping a range of frames.

use std::ops::RangeBounds;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

use crate::frame_range;

const NAME: &str = "trim";

pub(crate) fn trim(clip: Clip, frames: &impl RangeBounds<usize>) -> Result<Clip> {
    let mut output = clip.info().clone();
    let frames = frame_range::resolve(frames, output.frame_count, NAME, "frames")?;
    output.set_frame_count(frames.len());
    let first = frames.start;
    Ok(Clip::from_filter(vec![clip], Trim { output, first }))
}

struct Trim {
    output: ClipInfo,
    first: usize,
}

impl Filter for Trim {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, self.first + n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(0, self.first + n)?.clone())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Trim {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let source = inputs.get(0, self.first + n)?;
        Ok(GpuWork::same(&source, source.properties().clone()))
    }

    fn only_passes_frames_on(&self) -> bool {
        true
    }
}

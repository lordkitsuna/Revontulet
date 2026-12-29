//! `MainMemoryOutput`: the last node of a render that uses the GPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::internals;

/// Passes frames on. As a filter of the CPU it gets them in main memory, which
/// is where whoever renders a clip wants them. So the workers do the copying.
struct MainMemoryOutput {
    output: ClipInfo,
}

/// `clip`, with every frame in main memory.
pub(crate) fn wrap(clip: &Clip) -> Clip {
    let filter = MainMemoryOutput {
        output: clip.info().clone(),
    };
    Clip::from_filter(vec![clip.clone()], filter)
}

impl Filter for MainMemoryOutput {
    fn name(&self) -> &'static str {
        "output"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        // Whoever keeps the frame should not fill the GPU with it.
        inputs.get(0, n).map(internals::in_main_memory_only)
    }
}

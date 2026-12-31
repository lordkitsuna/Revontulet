//! The simplest possible evaluator.

use std::collections::HashMap;
use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::FrameRequest;
use revontulet_api::internals::MemoryUse;
use revontulet_engine::Graph;
use revontulet_engine::filter_call;

/// Makes frame `n` of `clip` on this thread. Slow, but simple enough to compare the engine's
/// scheduler with.
///
/// # Errors
/// If the graph is invalid, `clip` has no frame `n`, or a filter fails.
pub fn render_frame(clip: &Clip, n: usize) -> Result<Frame> {
    Reference::try_new(clip)?.frame(n)
}

/// Makes all frames of `clip` as [`render_frame`] does. Filters before it make each frame only once,
/// which is much faster than one call for each frame. All of them stay in memory until the end.
///
/// # Errors
/// If the graph is invalid, or a filter fails.
pub fn render_all(clip: &Clip) -> Result<Vec<Frame>> {
    let mut reference = Reference::try_new(clip)?;
    (0..clip.info().frame_count)
        .map(|n| reference.frame(n))
        .collect()
}

/// Makes frames of one clip, and keeps every frame that any filter has made. Without that, a chain
/// of filters that look at their neighbours would make the first ones again and again.
pub(crate) struct Reference<'clip> {
    clip: &'clip Clip,
    memory: Arc<MemoryUse>,
    /// By the clip and the number. `clip` keeps all clips before it alive, so their numbers stay
    /// theirs.
    made: HashMap<(usize, usize), Frame>,
}

impl<'clip> Reference<'clip> {
    pub(crate) fn try_new(clip: &'clip Clip) -> Result<Self> {
        Graph::try_new(clip)?;
        Ok(Self {
            clip,
            memory: Arc::default(),
            made: HashMap::new(),
        })
    }

    pub(crate) fn frame(&mut self, n: usize) -> Result<Frame> {
        let frame_count = self.clip.info().frame_count;
        if n >= frame_count {
            // The caller stands where a filter would, with the clip as its input 0.
            return Err(Error::OutOfRange {
                input: 0,
                frame: n,
                frame_count,
            });
        }
        self.render(self.clip, n)
    }

    fn render(&mut self, clip: &Clip, n: usize) -> Result<Frame> {
        let place = (internals::node_id(clip), n);
        if let Some(frame) = self.made.get(&place) {
            return Ok(frame.clone());
        }
        let mut ready = internals::new_inputs(clip);
        self.add(clip, &mut ready, filter_call::request(clip, n)?)?;
        let more = filter_call::request_more(clip, n, &ready)?;
        self.add(clip, &mut ready, more)?;
        let frame = filter_call::render(clip, n, &ready, &self.memory)?;
        self.made.insert(place, frame.clone());
        Ok(frame)
    }

    fn add(&mut self, clip: &Clip, ready: &mut Inputs, wanted: Vec<FrameRequest>) -> Result<()> {
        for request in wanted {
            let frame = self.render(&internals::inputs(clip)[request.input], request.frame)?;
            internals::insert(ready, request, frame);
        }
        Ok(())
    }
}

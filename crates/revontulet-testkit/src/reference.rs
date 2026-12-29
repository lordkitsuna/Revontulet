//! The simplest possible evaluator.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::FrameRequest;
use revontulet_engine::filter_call;
use revontulet_engine::graph;

/// Makes frame `n` of `clip` on this thread, without a cache. Slow, but simple
/// enough to compare the engine's scheduler with.
///
/// # Errors
/// If the graph is invalid, `clip` has no frame `n`, or a filter fails.
pub fn render_frame(clip: &Clip, n: usize) -> Result<Frame> {
    graph::validate(clip)?;
    let frame_count = clip.info().frame_count;
    if n >= frame_count {
        // The caller stands where a filter would, with `clip` as its input 0.
        return Err(Error::OutOfRange {
            input: 0,
            frame: n,
            frame_count,
        });
    }
    render(clip, n)
}

fn render(clip: &Clip, n: usize) -> Result<Frame> {
    let mut ready = internals::new_inputs(clip);
    add(clip, &mut ready, filter_call::request(clip, n)?)?;
    let more = filter_call::request_more(clip, n, &ready)?;
    add(clip, &mut ready, more)?;
    filter_call::render(clip, n, &ready)
}

fn add(clip: &Clip, ready: &mut Inputs, wanted: Vec<FrameRequest>) -> Result<()> {
    for request in wanted {
        let frame = render(&internals::inputs(clip)[request.input], request.frame)?;
        internals::insert(ready, request, frame);
    }
    Ok(())
}

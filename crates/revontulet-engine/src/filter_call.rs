//! Calls into a filter or source. The only place where panics are caught
//! (docs/decisions/0004).

use std::any::Any;
use std::panic;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::Result;
use revontulet_api::Source;
use revontulet_api::SourceReader;
use revontulet_api::internals;
use revontulet_api::internals::FrameRequest;
use revontulet_api::internals::Maker;
use revontulet_api::internals::MemoryUse;

use crate::graph::GpuRole;

/// The input frames that frame `n` of `clip` needs first.
///
/// # Errors
/// [`Error::InFilter`] if the filter panics or asks for a frame that does not
/// exist.
pub fn request(clip: &Clip, n: usize) -> Result<Vec<FrameRequest>> {
    guarded(clip, n, || {
        let mut requests = internals::new_requests(clip);
        if let Maker::Filter(filter) = internals::maker(clip) {
            filter.request(n, &mut requests);
        }
        internals::into_frame_requests(requests)
    })
}

/// The further input frames that frame `n` of `clip` needs, without those
/// already in `ready`.
///
/// # Errors
/// [`Error::InFilter`] if the filter fails, panics or asks for a frame that
/// does not exist.
pub fn request_more(clip: &Clip, n: usize, ready: &Inputs) -> Result<Vec<FrameRequest>> {
    guarded(clip, n, || {
        let mut requests = internals::new_requests(clip);
        if let Maker::Filter(filter) = internals::maker(clip) {
            filter.request_more(n, ready, &mut requests)?;
        }
        let mut wanted = internals::into_frame_requests(requests)?;
        wanted.retain(|&request| !internals::contains(ready, request));
        Ok(wanted)
    })
}

/// Makes frame `n` of `clip`, whose output info must be valid. New frames are
/// counted in `memory`.
///
/// # Errors
/// [`Error::InFilter`] if the filter fails, panics or makes a frame that does
/// not match its output info.
pub fn render(clip: &Clip, n: usize, inputs: &Inputs, memory: &Arc<MemoryUse>) -> Result<Frame> {
    guarded(clip, n, || {
        let context = internals::new_render_context(clip.info(), memory, None);
        let frame = match internals::maker(clip) {
            Maker::Filter(filter) => filter.render(n, inputs, &context)?,
            // The scheduler keeps readers open; this is for simple evaluators.
            Maker::Source(source) => source.open()?.read(n, &context)?,
        };
        check_shape(clip, frame)
    })
}

/// What the filter of `clip` offers to do if there is a GPU.
///
/// # Errors
/// [`Error::InFilter`] if it panics.
pub(crate) fn gpu_role(clip: &Clip) -> Result<GpuRole> {
    guarded(clip, 0, || {
        let Maker::Filter(filter) = internals::maker(clip) else {
            return Ok(GpuRole::None);
        };
        Ok(match filter.gpu() {
            None => GpuRole::None,
            Some(filter) if filter.only_passes_frames_on() => GpuRole::PassesFramesOn,
            Some(_) => GpuRole::Works,
        })
    })
}

/// Makes frame `n` of `clip` with the GPU version of its filter. `run` does the
/// work that it asks for.
///
/// # Errors
/// [`Error::InFilter`] if the filter or the work fails or panics, or the frame
/// does not match the output info.
pub(crate) fn render_on_gpu(
    clip: &Clip,
    n: usize,
    inputs: &Inputs,
    run: impl FnOnce(FrameShape, GpuWork) -> Result<Frame>,
) -> Result<Frame> {
    guarded(clip, n, || {
        let Maker::Filter(filter) = internals::maker(clip) else {
            unreachable!("a source does not work on the GPU");
        };
        let filter = filter.gpu().ok_or_else(|| Error::Gpu {
            reason: "the filter no longer offers to work there".to_owned(),
        })?;
        let work = filter.plan(n, &internals::new_gpu_inputs(inputs))?;
        check_shape(clip, run(clip.info().shape(), work)?)
    })
}

/// Reads frame `n` of a source. Opens `reader` if it is not open yet. New
/// frames are counted in `memory`, or in `gpu_memory` if there is one and the
/// source leaves them on the GPU.
///
/// # Errors
/// [`Error::InFilter`] if the source fails, panics or reads a frame that does
/// not match its output info.
pub fn read(
    clip: &Clip,
    source: &dyn Source,
    reader: &mut Option<Box<dyn SourceReader>>,
    n: usize,
    memory: &Arc<MemoryUse>,
    gpu_memory: Option<&Arc<MemoryUse>>,
) -> Result<Frame> {
    guarded(clip, n, || {
        let context = internals::new_render_context(clip.info(), memory, gpu_memory);
        let reader = match reader {
            Some(reader) => reader,
            None => reader.insert(source.open()?),
        };
        check_shape(clip, reader.read(n, &context)?)
    })
}

fn check_shape(clip: &Clip, frame: Frame) -> Result<Frame> {
    let expected = clip.info().shape();
    let found = frame.shape();
    if found != expected {
        return Err(Error::WrongOutput { expected, found });
    }
    Ok(frame)
}

/// Adds the filter and frame to an error.
pub(crate) fn in_filter(clip: &Clip, n: usize, error: Error) -> Error {
    Error::InFilter {
        filter: internals::name(clip),
        frame: n,
        source: Arc::new(error),
    }
}

/// Runs `call` and adds the filter and frame to any error. A panic becomes an
/// error too, and is recorded in the clip, which cannot be rendered again.
#[expect(
    clippy::disallowed_methods,
    reason = "a broken plugin must not take the program down (docs/decisions/0004)"
)]
fn guarded<T>(clip: &Clip, n: usize, call: impl FnOnce() -> Result<T>) -> Result<T> {
    let in_filter = |error| in_filter(clip, n, error);
    match panic::catch_unwind(AssertUnwindSafe(call)) {
        Ok(result) => result.map_err(in_filter),
        Err(payload) => {
            let error = in_filter(Error::Panicked {
                message: panic_message(payload.as_ref()),
            });
            internals::record_panic(clip, error.clone());
            Err(error)
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "no message".to_owned()
    }
}

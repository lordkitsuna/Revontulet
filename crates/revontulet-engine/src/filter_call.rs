//! Calls into a filter or source. The only place where panics are caught
//! (docs/decisions/0004).

use std::any::Any;
use std::panic;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::Inputs;
use revontulet_api::Result;
use revontulet_api::Source;
use revontulet_api::SourceReader;
use revontulet_api::internals;
use revontulet_api::internals::FrameRequest;
use revontulet_api::internals::Maker;
use revontulet_api::internals::MemoryUse;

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
        let context = internals::new_render_context(clip.info(), memory);
        let frame = match internals::maker(clip) {
            Maker::Filter(filter) => filter.render(n, inputs, &context)?,
            // The scheduler keeps readers open; this is for simple evaluators.
            Maker::Source(source) => source.open()?.read(n, &context)?,
        };
        check_shape(clip, frame)
    })
}

/// Reads frame `n` of a source. Opens `reader` if it is not open yet. New
/// frames are counted in `memory`.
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
) -> Result<Frame> {
    guarded(clip, n, || {
        let context = internals::new_render_context(clip.info(), memory);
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

/// Runs `call` and adds the filter and frame to any error. A panic becomes an
/// error too, and is recorded in the clip, which cannot be rendered again.
#[expect(
    clippy::disallowed_methods,
    reason = "a broken plugin must not take the program down (docs/decisions/0004)"
)]
fn guarded<T>(clip: &Clip, n: usize, call: impl FnOnce() -> Result<T>) -> Result<T> {
    let in_filter = |error| Error::InFilter {
        filter: internals::name(clip),
        frame: n,
        source: Arc::new(error),
    };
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

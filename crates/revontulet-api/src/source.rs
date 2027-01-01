//! The traits of everything that makes frames from outside the graph.

use crate::ClipInfo;
use crate::Frame;
use crate::RenderContext;
use crate::Result;

/// Where a clip's frames come from when they are not made from other clips,
/// such as a video file.
///
/// A source only describes the video. Decoders keep state, so each render
/// opens a [`SourceReader`] of its own and uses it on one thread only.
pub trait Source: Send + Sync + 'static {
    /// Shown in errors, logs and profiles. Read once, when the clip is made.
    fn name(&self) -> &str;

    /// The format, size and length. Read once, when the clip is made.
    fn output(&self) -> &ClipInfo;

    /// Starts reading. Called on the thread that will use the reader, so the
    /// reader may hold things that cannot move between threads.
    ///
    /// # Errors
    /// Whatever stops the source from starting.
    fn open(&self) -> Result<Box<dyn SourceReader>>;
}

/// Reads the frames of one [`Source`] for one render.
pub trait SourceReader {
    /// Reads frame `n`, into main memory. The engine takes it to the GPU where
    /// that is needed. Frames may be asked for in any order, mostly rising.
    /// The same number must always give the same frame.
    ///
    /// # Errors
    /// Whatever stops the source from reading the frame. Other frames may
    /// still be asked for afterwards.
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> Result<Frame>;
}

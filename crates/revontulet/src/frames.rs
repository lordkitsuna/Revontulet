//! Frames for the script itself, to look at or to write in its own way.

use std::ops::Bound;
use std::ops::RangeBounds;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::RenderSettings;
use revontulet_api::Result;
use revontulet_engine::Output;

use crate::sealed::Sealed;

/// Adds rendering to [`Clip`].
pub trait RenderExt: Sealed + Sized {
    /// Renders one frame, to look at its samples or at what it states, such as its colours. The
    /// samples are in main memory.
    ///
    /// This sets up everything that a render needs and ends it again. For more than a few frames
    /// take [`frames`](Self::frames), which also takes settings.
    ///
    /// # Errors
    /// If there is no such frame, or making it fails.
    fn frame(&self, n: usize) -> Result<Frame>;

    /// Renders these frames on several threads, and hands them out one after the other, the
    /// earliest first. Dropping the iterator ends the render.
    ///
    /// ```no_run
    /// use revontulet::RenderExt;
    /// use revontulet::RenderSettings;
    ///
    /// # fn times(clip: revontulet::Clip) -> revontulet::Result<()> {
    /// for frame in clip.frames(.., &RenderSettings::default())? {
    ///     println!("{:?}", frame?.properties().timestamp);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    /// If the clip lacks one of the frames or is impossible, or there is no GPU although
    /// `settings` requires it. After a frame that fails, the iterator gives the error and ends.
    fn frames(&self, range: impl RangeBounds<usize>, settings: &RenderSettings) -> Result<Frames>;
}

/// The frames that [`RenderExt::frames`] renders.
#[derive(Debug)]
pub struct Frames {
    output: Output,
}

impl RenderExt for Clip {
    fn frame(&self, n: usize) -> Result<Frame> {
        let count = self.info().frame_count;
        if n >= count {
            let reason = format!("it is {n}, but the clip has {count} frames");
            return Err(Error::invalid_argument("frame", "n", reason));
        }
        let mut output = Output::start(self, vec![n], &RenderSettings::default())?;
        output
            .next()
            .expect("a render gives each frame or an error")
    }

    fn frames(&self, range: impl RangeBounds<usize>, settings: &RenderSettings) -> Result<Frames> {
        let count = self.info().frame_count;
        // Not as for `trim`: a loop over no frames is fine, while a clip without any is not.
        let start = match range.start_bound() {
            Bound::Included(&start) => start,
            Bound::Excluded(&before) => before.saturating_add(1),
            Bound::Unbounded => 0,
        };
        let end = match range.end_bound() {
            Bound::Included(&last) => last.saturating_add(1),
            Bound::Excluded(&end) => end,
            Bound::Unbounded => count,
        };
        if start > end || end > count {
            let reason = format!("it goes from {start} to {end}, but the clip has {count} frames");
            return Err(Error::invalid_argument("frames", "range", reason));
        }
        let output = Output::start(self, (start..end).collect(), settings)?;
        Ok(Frames { output })
    }
}

impl Iterator for Frames {
    type Item = Result<Frame>;

    fn next(&mut self) -> Option<Result<Frame>> {
        self.output.next()
    }
}

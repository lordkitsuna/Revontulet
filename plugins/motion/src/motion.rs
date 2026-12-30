//! What a search finds.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

use crate::blocks::Blocks;

/// How the blocks of each frame move, to and from the frames around it. Any clip of the same
/// size and length can use it, not only the one that was searched.
#[derive(Clone, Debug)]
pub struct Motion {
    pub(crate) blocks: Blocks,
    /// Of the clip that was searched.
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) frame_count: usize,
    pub(crate) fields: Vec<Field>,
}

/// The motion between each frame and the one so many later.
#[derive(Clone, Debug)]
pub(crate) struct Field {
    /// Negative for earlier frames.
    pub offset: isize,
    /// One sample for each block. The planes are how far it moves to the right and down, in
    /// quarters of a sample, and how much it differs there. That is the sum of the differences
    /// of 64 samples, in steps of 8-bit video, or [`NOTHING_THERE`].
    pub vectors: Clip,
}

/// The difference if there is no such frame, or if it shows another scene.
pub(crate) const NOTHING_THERE: f32 = 1e6;

impl Motion {
    /// How many frames before and after each frame it knows.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.fields.len() / 2
    }

    /// Fails if `clip` is not like the one that was searched.
    pub(crate) fn check(&self, clip: &Clip, filter: &'static str) -> Result<()> {
        let info = clip.info();
        let is_alike = (info.width, info.height) == (self.width, self.height)
            && info.frame_count == self.frame_count;
        if is_alike {
            return Ok(());
        }
        Err(Error::InvalidArgument {
            filter,
            argument: "motion",
            reason: format!(
                "it is of {} frames of {} by {}, but the clip has {} of {} by {}",
                self.frame_count,
                self.width,
                self.height,
                info.frame_count,
                info.width,
                info.height
            ),
        })
    }
}

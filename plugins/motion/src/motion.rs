//! What a search finds.

use revontulet_api::Clip;
#[cfg(test)]
use revontulet_api::ClipInfo;
use revontulet_api::Error;
#[cfg(test)]
use revontulet_api::FrameProperties;
#[cfg(test)]
use revontulet_api::FrameShape;
#[cfg(test)]
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
#[cfg(test)]
use revontulet_api::SampleFormat;
#[cfg(test)]
use revontulet_testkit::Position;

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
    /// Motion to the frames before and after, as painted. The first number is the offset.
    #[cfg(test)]
    pub(crate) fn painted(
        blocks: Blocks,
        [width, height]: [usize; 2],
        frame_count: usize,
        paint: impl Fn(isize, Position) -> f32 + Clone + Send + Sync + 'static,
    ) -> Self {
        let format = SampleFormat::F32;
        let shape = FrameShape::new(format, PlaneLayout::Rgb, blocks.across, blocks.down);
        let info = ClipInfo::try_new(shape, frame_count).expect("a valid clip");
        let fields = [-1, 1].map(|offset| {
            let paint = paint.clone();
            let paint = move |at: Position| paint(offset, at);
            let properties = FrameProperties::default();
            Field {
                offset,
                vectors: revontulet_testkit::painted_clip(info.clone(), properties, paint),
            }
        });
        Self {
            blocks,
            width,
            height,
            frame_count,
            fields: fields.into(),
        }
    }

    /// How many frames before and after each frame it knows.
    #[must_use]
    pub fn frames(&self) -> usize {
        self.fields.len() / 2
    }

    /// The motion to the frame that is `offset` later. Fails if it was not searched.
    pub(crate) fn field(&self, offset: isize, filter: &'static str) -> Result<&Field> {
        let mut fields = self.fields.iter();
        let field = fields.find(|field| field.offset == offset);
        field.ok_or_else(|| {
            Error::invalid_argument(
                filter,
                "offset",
                format!(
                    "it is {offset}, but the motion is known for up to {} frames before and after",
                    self.frames()
                ),
            )
        })
    }

    /// Fails if `clip` is not like the one that was searched. `argument` is what the motion came
    /// as.
    pub(crate) fn check(
        &self,
        clip: &Clip,
        filter: &'static str,
        argument: &'static str,
    ) -> Result<()> {
        let info = clip.info();
        let is_alike = (info.width, info.height) == (self.width, self.height)
            && info.frame_count == self.frame_count;
        if is_alike {
            return Ok(());
        }
        Err(Error::invalid_argument(
            filter,
            argument,
            format!(
                "it is of {} frames of {} by {}, but the clip has {} of {} by {}",
                self.frame_count,
                self.width,
                self.height,
                info.frame_count,
                info.width,
                info.height
            ),
        ))
    }
}

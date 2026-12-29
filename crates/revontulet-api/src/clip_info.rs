//! The format, size and length of a clip.

use crate::Error;
use crate::FrameShape;
use crate::PlaneLayout;
use crate::PlaneSize;
use crate::Result;
use crate::SampleFormat;

/// The format, size and length of a clip. Every frame of a clip has the same
/// format and size.
///
/// A filter usually clones its input's info and changes what differs. The
/// result is checked before the first frame renders.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClipInfo {
    /// How each sample is stored.
    pub sample: SampleFormat,
    /// Which planes a frame has.
    pub layout: PlaneLayout,
    /// Width of the first plane, in samples.
    pub width: usize,
    /// Height of the first plane, in rows.
    pub height: usize,
    /// Number of frames.
    pub frame_count: usize,
}

impl ClipInfo {
    /// The largest width and height allowed.
    pub const MAX_DIMENSION: usize = 65_536;

    /// Describes a clip.
    ///
    /// # Errors
    /// [`Error::InvalidClip`] if the size or length is zero or too large.
    pub fn try_new(shape: FrameShape, frame_count: usize) -> Result<Self> {
        let info = Self {
            sample: shape.sample,
            layout: shape.layout,
            width: shape.width,
            height: shape.height,
            frame_count,
        };
        info.validate()?;
        Ok(info)
    }

    /// Checks the size and length. The engine does this for every clip before
    /// the first frame renders.
    ///
    /// # Errors
    /// [`Error::InvalidClip`] if the size or length is zero or too large.
    pub fn validate(&self) -> Result<()> {
        let dimensions = 1..=Self::MAX_DIMENSION;
        let reason = if !dimensions.contains(&self.width) || !dimensions.contains(&self.height) {
            format!(
                "the size is {}x{}, but both sides must be from 1 to {}",
                self.width,
                self.height,
                Self::MAX_DIMENSION
            )
        } else if self.frame_count == 0 {
            "it has no frames".to_owned()
        } else if self.shape().byte_count().is_none() {
            "one frame would not fit in this computer's address space".to_owned()
        } else {
            return Ok(());
        };
        Err(Error::InvalidClip { reason })
    }

    /// The format and size of each frame.
    #[must_use]
    pub fn shape(&self) -> FrameShape {
        FrameShape::new(self.sample, self.layout, self.width, self.height)
    }

    /// Number of planes in each frame.
    #[must_use]
    pub fn plane_count(&self) -> usize {
        self.layout.plane_count()
    }

    /// Size of one plane, or `None` if there is no such plane.
    #[must_use]
    pub fn plane_size(&self, plane: usize) -> Option<PlaneSize> {
        self.shape().plane_size(plane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(width: usize, height: usize, frame_count: usize) -> Result<ClipInfo> {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, width, height);
        ClipInfo::try_new(shape, frame_count)
    }

    #[test]
    fn accepts_the_smallest_clip() {
        assert!(info(1, 1, 1).is_ok(), "1x1 with one frame is valid");
    }

    #[test]
    fn rejects_empty_and_oversized_clips() {
        for (width, height, frames) in [
            (0, 1, 1),
            (1, 0, 1),
            (1, 1, 0),
            (ClipInfo::MAX_DIMENSION + 1, 1, 1),
            (1, usize::MAX, 1),
        ] {
            assert!(
                matches!(info(width, height, frames), Err(Error::InvalidClip { .. })),
                "{width}x{height} with {frames} frames must be rejected"
            );
        }
    }
}

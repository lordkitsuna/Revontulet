//! The format, size and length of a clip.

use crate::Error;
use crate::FrameShape;
use crate::PlaneLayout;
use crate::PlaneSize;
use crate::Rational;
use crate::Result;
use crate::SampleFormat;

/// The format, size and length of a clip. Every frame of a clip has the same
/// format and size.
///
/// A filter usually clones its input's info and changes what differs. For
/// the number of frames there is [`set_frame_count`](Self::set_frame_count). The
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
    /// Frames per second, if every frame is shown equally long. `None` if that
    /// is not so, or not known.
    pub frame_rate: Option<Rational>,
}

impl ClipInfo {
    /// The largest width and height allowed.
    pub const MAX_DIMENSION: usize = 65_536;

    /// Describes a clip without a constant frame rate. Set `frame_rate`
    /// afterwards if there is one.
    ///
    /// # Errors
    /// [`Error::InvalidClip`] if the size, length or frame rate is impossible.
    pub fn try_new(shape: FrameShape, frame_count: usize) -> Result<Self> {
        let info = Self {
            sample: shape.sample,
            layout: shape.layout,
            width: shape.width,
            height: shape.height,
            frame_count,
            frame_rate: None,
        };
        info.validate()?;
        Ok(info)
    }

    /// Changes the number of frames. Filters that add, drop or reorder frames
    /// use this and not the field, also if the number stays the same: if later
    /// versions know more about each frame, it forgets that. `frame_rate` stays
    /// as it is.
    pub fn set_frame_count(&mut self, frame_count: usize) {
        self.frame_count = frame_count;
    }

    /// Checks the size, length and frame rate. The engine does this for every clip before
    /// the first frame renders.
    ///
    /// # Errors
    /// [`Error::InvalidClip`] if the size, length or frame rate is impossible.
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
        } else if self
            .frame_rate
            .is_some_and(|rate| rate.numerator <= 0 || rate.denominator <= 0)
        {
            "the frame rate must be above zero".to_owned()
        } else if self.shape().byte_count().is_none() {
            "one frame would not fit in this computer's address space".to_owned()
        } else {
            return Ok(());
        };
        Err(Error::invalid_clip(reason))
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
    fn rejects_impossible_frame_rates() {
        let mut info = info(1, 1, 1).expect("a valid clip");
        for (rate, valid) in [
            (Rational::new(24_000, 1001), true),
            (Rational::new(0, 1), false),
            (Rational::new(25, 0), false),
            (Rational::new(-25, -1), false),
        ] {
            info.frame_rate = Some(rate);
            assert_eq!(info.validate().is_ok(), valid, "{rate:?}");
        }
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

//! Sample formats, plane layouts and the shape of a frame.

/// How each sample is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SampleFormat {
    /// 8-bit integers, stored as `u8`.
    U8,
    /// 10-bit integers in the low bits of a `u16`.
    U10,
    /// 12-bit integers in the low bits of a `u16`.
    U12,
    /// 16-bit integers, stored as `u16`.
    U16,
    /// 32-bit floats, stored as `f32`. Black is 0 and white is 1, whatever the
    /// range property says. U and V go from -0.5 to 0.5. Values beyond these are
    /// allowed.
    F32,
}

impl SampleFormat {
    /// Bytes one sample takes in memory.
    #[must_use]
    pub fn bytes_per_sample(self) -> usize {
        match self {
            Self::U8 => 1,
            Self::U10 | Self::U12 | Self::U16 => 2,
            Self::F32 => 4,
        }
    }

    /// Whether samples are floats, with black at 0 and white at 1. Ask this
    /// where the meaning of the numbers matters, and not for
    /// [`F32`](Self::F32): later versions may have other floats.
    #[must_use]
    pub fn is_float(self) -> bool {
        self.max_value().is_none()
    }

    /// The largest integer value, or `None` for floats.
    #[must_use]
    pub fn max_value(self) -> Option<u16> {
        match self {
            Self::U8 => Some(255),
            Self::U10 => Some(1023),
            Self::U12 => Some(4095),
            Self::U16 => Some(u16::MAX),
            Self::F32 => None,
        }
    }
}

/// Which planes a frame has, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PlaneLayout {
    /// One plane of brightness.
    Grey,
    /// Y, U, V. Chroma has half the width and half the height.
    Yuv420,
    /// Y, U, V. Chroma has half the width.
    Yuv422,
    /// Y, U, V, all the same size.
    Yuv444,
    /// Red, green, blue, all the same size.
    Rgb,
}

impl PlaneLayout {
    /// Number of planes.
    #[must_use]
    pub fn plane_count(self) -> usize {
        match self {
            Self::Grey => 1,
            Self::Yuv420 | Self::Yuv422 | Self::Yuv444 | Self::Rgb => 3,
        }
    }
}

/// The size of one plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct PlaneSize {
    /// Samples in a row.
    pub width: usize,
    /// Number of rows.
    pub height: usize,
}

impl PlaneSize {
    /// The given samples in a row and number of rows.
    #[must_use]
    pub fn new(width: usize, height: usize) -> Self {
        Self { width, height }
    }
}

/// The format and size of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FrameShape {
    /// How each sample is stored.
    pub sample: SampleFormat,
    /// Which planes there are.
    pub layout: PlaneLayout,
    /// Width of the first plane, in samples.
    pub width: usize,
    /// Height of the first plane, in rows.
    pub height: usize,
}

impl FrameShape {
    /// Describes a frame. The size is checked when a clip uses it.
    #[must_use]
    pub fn new(sample: SampleFormat, layout: PlaneLayout, width: usize, height: usize) -> Self {
        Self {
            sample,
            layout,
            width,
            height,
        }
    }

    /// Size of one plane, or `None` if there is no such plane. Halved chroma
    /// sizes round up, so odd frame sizes keep their last row and column.
    #[must_use]
    pub fn plane_size(&self, plane: usize) -> Option<PlaneSize> {
        if plane >= self.layout.plane_count() {
            return None;
        }
        let (across, down) = match self.layout {
            PlaneLayout::Yuv420 if plane > 0 => (2, 2),
            PlaneLayout::Yuv422 if plane > 0 => (2, 1),
            _ => (1, 1),
        };
        Some(PlaneSize {
            width: self.width.div_ceil(across),
            height: self.height.div_ceil(down),
        })
    }

    /// Bytes all planes take together, or `None` if that overflows.
    #[must_use]
    pub fn byte_count(&self) -> Option<usize> {
        let mut total: usize = 0;
        for plane in 0..self.layout.plane_count() {
            let size = self.plane_size(plane)?;
            let samples = size.width.checked_mul(size.height)?;
            total = total.checked_add(samples.checked_mul(self.sample.bytes_per_sample())?)?;
        }
        Some(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_floats_are_floats() {
        for (sample, is_float) in [
            (SampleFormat::U8, false),
            (SampleFormat::U10, false),
            (SampleFormat::U12, false),
            (SampleFormat::U16, false),
            (SampleFormat::F32, true),
        ] {
            assert_eq!(sample.is_float(), is_float, "{sample:?}");
        }
    }

    #[test]
    fn odd_chroma_sizes_round_up() {
        let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Yuv420, 5, 3);
        let expected = PlaneSize {
            width: 3,
            height: 2,
        };
        assert_eq!(shape.plane_size(1), Some(expected));
        assert_eq!(shape.plane_size(3), None);
        assert_eq!(shape.byte_count(), Some((15 + 6 + 6) * 2));
    }

    #[test]
    fn byte_count_reports_overflow() {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, usize::MAX, 2);
        assert_eq!(shape.byte_count(), None);
    }
}

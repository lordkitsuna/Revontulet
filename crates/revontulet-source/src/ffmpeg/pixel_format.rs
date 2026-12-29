//! FFmpeg's names for sample formats and plane layouts.

use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;

/// What one of FFmpeg's pixel format names means here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PixelFormat {
    pub(crate) sample: SampleFormat,
    pub(crate) layout: PlaneLayout,
    /// The old `yuvj` formats use every value, whatever the file says.
    pub(crate) is_full_range: bool,
}

impl PixelFormat {
    /// `None` if no conversion-free match exists.
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        let (base, sample) = if let Some(base) = name.strip_suffix("10le") {
            (base, SampleFormat::U10)
        } else if let Some(base) = name.strip_suffix("12le") {
            (base, SampleFormat::U12)
        } else if let Some(base) = name.strip_suffix("16le") {
            (base, SampleFormat::U16)
        } else if let Some(base) = name.strip_suffix("f32le") {
            (base, SampleFormat::F32)
        } else {
            (name, SampleFormat::U8)
        };
        let (layout, is_full_range) = match base {
            "gray" => (PlaneLayout::Grey, false),
            "gbrp" => (PlaneLayout::Rgb, false),
            "yuv420p" => (PlaneLayout::Yuv420, false),
            "yuv422p" => (PlaneLayout::Yuv422, false),
            "yuv444p" => (PlaneLayout::Yuv444, false),
            "yuvj420p" => (PlaneLayout::Yuv420, true),
            "yuvj422p" => (PlaneLayout::Yuv422, true),
            "yuvj444p" => (PlaneLayout::Yuv444, true),
            _ => return None,
        };
        Some(Self {
            sample,
            layout,
            is_full_range,
        })
    }

    /// Our plane numbers in the order FFmpeg writes them.
    pub(crate) fn plane_order(self) -> &'static [usize] {
        match self.layout {
            PlaneLayout::Grey => &[0],
            // Green, blue, red.
            PlaneLayout::Rgb => &[1, 2, 0],
            _ => &[0, 1, 2],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_what_it_can_hold() {
        let format = PixelFormat::from_name("yuv422p10le").expect("a known format");
        assert_eq!(format.sample, SampleFormat::U10, "10 bits");
        assert_eq!(format.layout, PlaneLayout::Yuv422, "half width");
        for other in ["nv12", "rgb24", "yuv420p10be", "yuva420p", "yuv420p9le", ""] {
            assert_eq!(PixelFormat::from_name(other), None, "{other}");
        }
    }
}

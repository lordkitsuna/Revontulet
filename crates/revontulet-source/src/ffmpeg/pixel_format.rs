//! FFmpeg's names for sample formats and plane layouts.

use std::borrow::Cow;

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

    /// The format to ask FFmpeg for, which has the same numbers in an order that `from_name` knows.
    /// Transparency is left out.
    pub(crate) fn with_same_numbers(name: &str) -> Cow<'_, str> {
        let known = match name {
            "rgb24" | "bgr24" | "rgba" | "bgra" | "argb" | "abgr" | "rgb0" | "bgr0" | "0rgb"
            | "0bgr" | "gbrap" | "pal8" => "gbrp",
            "gbrap10le" | "gbrap10be" => "gbrp10le",
            "gbrap12le" | "gbrap12be" => "gbrp12le",
            "rgb48le" | "rgb48be" | "bgr48le" | "bgr48be" | "rgba64le" | "rgba64be"
            | "bgra64le" | "bgra64be" | "gbrap16le" | "gbrap16be" => "gbrp16le",
            "monob" | "monow" | "ya8" => "gray",
            "ya16le" | "ya16be" => "gray16le",
            _ => {
                let opaque = match name.strip_prefix("yuva") {
                    Some(rest) => Cow::Owned(format!("yuv{rest}")),
                    None => Cow::Borrowed(name),
                };
                return match opaque.strip_suffix("be") {
                    Some(base) => Cow::Owned(format!("{base}le")),
                    None => opaque,
                };
            }
        };
        Cow::Borrowed(known)
    }

    /// What FFmpeg has to convert to before that, as its direct way changes some numbers
    /// (`docs/pitfalls.md`).
    pub(crate) fn detour(name: &str) -> Option<&'static str> {
        match name {
            "pal8" => Some("rgb24"),
            "gbrap10le" | "gbrap10be" | "gbrap12le" | "gbrap12be" | "gbrap16le" | "gbrap16be" => {
                Some("rgba64le")
            }
            _ => None,
        }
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

    #[test]
    fn other_orders_of_the_same_numbers_are_asked_for_in_ours() {
        for (name, expected) in [
            ("bgr0", "gbrp"),
            ("rgba64be", "gbrp16le"),
            ("yuv420p10be", "yuv420p10le"),
            ("yuv420p", "yuv420p"),
            ("nv12", "nv12"),
        ] {
            assert_eq!(PixelFormat::with_same_numbers(name), expected, "{name}");
        }
    }
}

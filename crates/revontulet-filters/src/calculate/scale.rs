//! Samples of all formats as numbers from 0 to 255.

use revontulet_api::ClipInfo;
use revontulet_api::PlaneLayout;

/// A sample times `factor` plus `offset` is the number in a formula.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scale {
    pub factor: f32,
    pub offset: f32,
}

impl Scale {
    /// Leaves samples as they are.
    pub(super) const STORED: Self = Self {
        factor: 1.0,
        offset: 0.0,
    };

    pub(crate) fn new(info: &ClipInfo, plane: usize) -> Self {
        let is_colour_difference = plane > 0 && info.layout != PlaneLayout::Rgb;
        match info.sample.max_value() {
            None => Self {
                factor: 255.0,
                offset: if is_colour_difference { 128.0 } else { 0.0 },
            },
            // A power of two, so nothing is rounded.
            Some(most) => Self {
                factor: 256.0 / (f32::from(most) + 1.0),
                offset: 0.0,
            },
        }
    }

    pub(super) fn to_number(self, sample: f32) -> f32 {
        sample * self.factor + self.offset
    }

    /// The factor back to samples.
    pub(super) fn back(self) -> f32 {
        1.0 / self.factor
    }

    pub(crate) fn to_sample(self, number: f32) -> f32 {
        (number - self.offset) * self.back()
    }
}

#[cfg(test)]
mod tests {
    use revontulet_api::FrameShape;
    use revontulet_api::SampleFormat;

    use super::*;

    fn scale(sample: SampleFormat, layout: PlaneLayout, plane: usize) -> Scale {
        let info = ClipInfo::try_new(FrameShape::new(sample, layout, 16, 16), 1);
        Scale::new(&info.expect("a valid clip"), plane)
    }

    #[test]
    fn a_number_means_the_same_in_all_formats() {
        for (sample, white, grey) in [
            (SampleFormat::U8, 235.0, 128.0),
            (SampleFormat::U10, 940.0, 512.0),
            (SampleFormat::U12, 3760.0, 2048.0),
            (SampleFormat::U16, 60160.0, 32768.0),
        ] {
            assert_eq!(
                scale(sample, PlaneLayout::Yuv420, 0).to_number(white),
                235.0
            );
            assert_eq!(
                scale(sample, PlaneLayout::Yuv420, 0).to_sample(235.0),
                white
            );
            assert_eq!(scale(sample, PlaneLayout::Yuv420, 1).to_number(grey), 128.0);
        }
        let float = |layout, plane| scale(SampleFormat::F32, layout, plane);
        assert_eq!(float(PlaneLayout::Yuv444, 0).to_number(1.0), 255.0);
        assert_eq!(float(PlaneLayout::Yuv444, 2).to_number(0.0), 128.0);
        assert_eq!(float(PlaneLayout::Yuv444, 2).to_sample(128.0), 0.0);
        assert_eq!(float(PlaneLayout::Rgb, 2).to_number(1.0), 255.0);
    }
}

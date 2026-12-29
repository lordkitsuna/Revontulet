//! Where samples sit in the picture.

use revontulet_api::ChromaLocation;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::PlaneSize;
use revontulet_api::SampleFormat;

/// Sample positions along one side of the picture, measured in luma samples
/// from the picture's edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spacing {
    /// From one sample to the next.
    pub step: f64,
    /// The middle of the first sample.
    pub first: f64,
}

impl Spacing {
    /// Luma samples, and chroma samples of full resolution.
    pub(crate) const LUMA: Self = Self {
        step: 1.0,
        first: 0.5,
    };
}

/// Sample positions in both directions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Grid {
    pub across: Spacing,
    pub down: Spacing,
}

impl Grid {
    pub(crate) const LUMA: Self = Self {
        across: Spacing::LUMA,
        down: Spacing::LUMA,
    };

    /// Where the chroma samples are. `None` if the layout leaves it open and
    /// `location` does not say.
    pub(crate) fn of_chroma(layout: PlaneLayout, location: ChromaLocation) -> Option<Self> {
        let size = subsampling(layout);
        if size.width == 1 && size.height == 1 {
            return Some(Self::LUMA);
        }
        let location = match location {
            // The video standards place 4:2:2 chroma on the left column, and
            // state a location for 4:2:0 only.
            ChromaLocation::Unspecified if size.height == 1 => ChromaLocation::Left,
            stated => stated,
        };
        // On the first luma sample, between it and the second, on the second.
        const START: f64 = 0.5;
        const MIDDLE: f64 = 1.0;
        const END: f64 = 1.5;
        let (across, down) = match location {
            ChromaLocation::Left => (START, MIDDLE),
            ChromaLocation::Center => (MIDDLE, MIDDLE),
            ChromaLocation::TopLeft => (START, START),
            ChromaLocation::Top => (MIDDLE, START),
            ChromaLocation::BottomLeft => (START, END),
            ChromaLocation::Bottom => (MIDDLE, END),
            _ => return None,
        };
        let spacing = |samples, first| match samples {
            1 => Spacing::LUMA,
            _ => Spacing { step: 2.0, first },
        };
        Some(Self {
            across: spacing(size.width, across),
            down: spacing(size.height, down),
        })
    }
}

/// How many luma samples one chroma sample covers in each direction, 1 or 2.
pub(crate) fn subsampling(layout: PlaneLayout) -> PlaneSize {
    let shape = FrameShape::new(SampleFormat::U8, layout, 2, 2);
    let mut size = shape.plane_size(0).expect("every layout has a first plane");
    if let Some(chroma) = shape.plane_size(1) {
        size.width = 2 / chroma.width;
        size.height = 2 / chroma.height;
    } else {
        size.width = 1;
        size.height = 1;
    }
    size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsampling_follows_the_layout() {
        for (layout, width, height) in [
            (PlaneLayout::Grey, 1, 1),
            (PlaneLayout::Yuv420, 2, 2),
            (PlaneLayout::Yuv422, 2, 1),
            (PlaneLayout::Yuv444, 1, 1),
            (PlaneLayout::Rgb, 1, 1),
        ] {
            let found = subsampling(layout);
            assert_eq!((found.width, found.height), (width, height), "{layout:?}");
        }
    }

    #[test]
    fn only_420_needs_a_stated_location() {
        let unknown = ChromaLocation::Unspecified;
        assert_eq!(Grid::of_chroma(PlaneLayout::Yuv420, unknown), None);
        assert_eq!(
            Grid::of_chroma(PlaneLayout::Yuv422, unknown),
            Grid::of_chroma(PlaneLayout::Yuv422, ChromaLocation::Left)
        );
        assert_eq!(
            Grid::of_chroma(PlaneLayout::Yuv444, unknown),
            Some(Grid::LUMA)
        );
    }
}

//! What is known about a frame besides its samples.

use crate::ColourDescription;
use crate::FrameShape;
use crate::Rational;

/// What is known about a frame besides its samples.
///
/// Properties are never copied automatically. A filter uses
/// [`RenderContext::new_frame_like`](crate::RenderContext::new_frame_like) to
/// keep them, then changes any that no longer apply.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct FrameProperties {
    /// When the frame is shown, in seconds on the timeline of its file, which
    /// need not start at zero.
    pub timestamp: Option<Rational>,
    /// How long the frame is shown, in seconds.
    pub duration: Option<Rational>,
    /// How wide a pixel is shown for its height, such as 32/27 on a wide DVD. 1/1
    /// is square, as on nearly all others. A filter that changes the size calls
    /// [`scale_pixels`](Self::scale_pixels).
    pub pixel_aspect: Option<Rational>,
    /// How sample values map to colours.
    pub colour: ColourDescription,
    /// Whether the frame holds two fields, and which comes first.
    pub field_order: FieldOrder,
    /// How the frame was compressed in its file.
    pub picture_type: Option<PictureType>,
    /// What an HDR video says about its brightness.
    pub hdr: HdrMetadata,
}

impl FrameProperties {
    /// Changes `pixel_aspect` for a picture that was scaled from one size to
    /// another, so that it is still shown in the same proportions.
    ///
    /// Sizes are often rounded, such as to multiples of 16. So pixels that come
    /// within 2 % of being square are square, and otherwise a change of less than 2 %
    /// is none.
    pub fn scale_pixels(&mut self, before: FrameShape, after: FrameShape) {
        let Some(aspect) = self.pixel_aspect else {
            return;
        };
        let size = |shape: FrameShape| (shape.width as i128, shape.height as i128);
        let ((width, height), (new_width, new_height)) = (size(before), size(after));
        let change = (width * new_height, height * new_width);
        let scaled = i128::from(aspect.numerator)
            .checked_mul(change.0)
            .zip(i128::from(aspect.denominator).checked_mul(change.1));
        self.pixel_aspect = match scaled {
            Some(scaled) if is_about_one(scaled) => Some(Rational::new(1, 1)),
            _ if is_about_one(change) => Some(aspect),
            Some(scaled) => fraction(scaled),
            None => None,
        };
    }
}

/// Whether two numbers above 0 are less than 2 % of the smaller one apart.
fn is_about_one((numerator, denominator): (i128, i128)) -> bool {
    let apart = numerator.saturating_sub(denominator).saturating_abs();
    apart.saturating_mul(50) < numerator.min(denominator)
}

/// The fraction in lowest terms. `None` if it does not fit.
fn fraction((numerator, denominator): (i128, i128)) -> Option<Rational> {
    let (mut divisor, mut rest) = (numerator.unsigned_abs(), denominator.unsigned_abs());
    while rest != 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    let divisor = i128::try_from(divisor)
        .ok()
        .filter(|divisor| *divisor > 0)?;
    Some(Rational::new(
        i64::try_from(numerator / divisor).ok()?,
        i64::try_from(denominator / divisor).ok()?,
    ))
}

/// What an HDR video says about its brightness, for screens and for filters
/// that map it to other screens.
///
/// A filter that changes brightness or colours so much that this is no longer
/// true, such as one that makes SDR, clears all of it with
/// `properties.hdr = HdrMetadata::default()`. That also clears fields that
/// later versions add.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct HdrMetadata {
    /// The screen the video was made on.
    pub mastering_display: Option<MasteringDisplay>,
    /// How bright the video gets.
    pub content_light: Option<ContentLight>,
}

/// Whether a frame holds two fields, and which comes first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FieldOrder {
    /// Not known.
    #[default]
    Unspecified,
    /// One picture, not two fields.
    Progressive,
    /// Interlaced: the field with the top row comes first.
    TopFirst,
    /// Interlaced: the field with the second row comes first.
    BottomFirst,
}

/// How a frame was compressed in its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PictureType {
    /// Compressed on its own.
    Intra,
    /// Predicted from other frames, at most one per block.
    Predicted,
    /// Predicted from up to two other frames per block.
    Bidirectional,
}

/// A colour as CIE 1931 x and y coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Chromaticity {
    /// The x coordinate.
    pub x: Rational,
    /// The y coordinate.
    pub y: Rational,
}

impl Chromaticity {
    /// The colour at `x`, `y`.
    #[must_use]
    pub fn new(x: Rational, y: Rational) -> Self {
        Self { x, y }
    }
}

/// The screen an HDR video was made on (SMPTE ST 2086). Either half may be
/// missing from a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct MasteringDisplay {
    /// The screen's red.
    pub red: Option<Chromaticity>,
    /// The screen's green.
    pub green: Option<Chromaticity>,
    /// The screen's blue.
    pub blue: Option<Chromaticity>,
    /// The screen's white.
    pub white: Option<Chromaticity>,
    /// Its darkest black, in candela per square metre.
    pub min_luminance: Option<Rational>,
    /// Its brightest white, in candela per square metre.
    pub max_luminance: Option<Rational>,
}

/// How bright an HDR video gets (CTA-861.3), in candela per square metre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ContentLight {
    /// The brightest pixel of the whole video (MaxCLL).
    pub max_content: u32,
    /// The highest average brightness of any frame (MaxFALL).
    pub max_frame_average: u32,
}

impl ContentLight {
    /// The given brightest pixel and highest frame average.
    #[must_use]
    pub fn new(max_content: u32, max_frame_average: u32) -> Self {
        Self {
            max_content,
            max_frame_average,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlaneLayout;
    use crate::SampleFormat;

    fn scaled(aspect: [i64; 2], before: [usize; 2], after: [usize; 2]) -> Option<Rational> {
        let shape = |[width, height]: [usize; 2]| {
            FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, height)
        };
        let mut properties = FrameProperties {
            pixel_aspect: Some(Rational::new(aspect[0], aspect[1])),
            ..FrameProperties::default()
        };
        properties.scale_pixels(shape(before), shape(after));
        properties.pixel_aspect
    }

    #[test]
    fn scaled_pictures_keep_their_proportions() {
        for (aspect, before, after, expected) in [
            // A wide DVD to square pixels, and to a field.
            ([32, 27], [720, 480], [854, 480], [1, 1]),
            ([32, 27], [720, 480], [720, 240], [16, 27]),
            ([32, 27], [720, 480], [1440, 960], [32, 27]),
            ([1, 1], [1920, 1080], [1280, 720], [1, 1]),
            // 800 rows to 536 in place of 533.3.
            ([1, 1], [1920, 800], [1280, 536], [1, 1]),
            ([1, 1], [1920, 1080], [960, 1080], [2, 1]),
            ([2, 1], [960, 1080], [1920, 1080], [1, 1]),
            // Small changes count if they make pixels square.
            ([853, 848], [848, 480], [853, 480], [1, 1]),
            ([32, 27], [720, 480], [720, 486], [32, 27]),
            // Just under 2 %, there and back.
            ([1, 1], [1920, 1080], [1958, 1080], [1, 1]),
            ([1, 1], [1958, 1080], [1920, 1080], [1, 1]),
            ([1, 1], [1959, 1080], [1920, 1080], [653, 640]),
            ([1, 1], [1920, 1080], [1959, 1080], [640, 653]),
        ] {
            let found = scaled(aspect, before, after);
            let expected = Some(Rational::new(expected[0], expected[1]));
            assert_eq!(found, expected, "{aspect:?} from {before:?} to {after:?}");
        }
        assert_eq!(scaled([i64::MAX, 1], [9, 1], [1, 1]), None, "too large");
        let mut unknown = FrameProperties::default();
        let shape = |width| FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, 8);
        unknown.scale_pixels(shape(8), shape(16));
        assert_eq!(unknown.pixel_aspect, None, "it stays unknown");
    }
}

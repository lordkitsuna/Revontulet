//! What is known about a frame besides its samples.

use crate::ColourDescription;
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
    /// How sample values map to colours.
    pub colour: ColourDescription,
    /// Whether the frame holds two fields, and which comes first.
    pub field_order: FieldOrder,
    /// How the frame was compressed in its file.
    pub picture_type: Option<PictureType>,
    /// What an HDR video says about its brightness.
    pub hdr: HdrMetadata,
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

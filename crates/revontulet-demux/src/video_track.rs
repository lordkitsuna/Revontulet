//! `VideoTrack`: what a container says about its video.

/// The video codecs this project can decode itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    Av1,
    Vp9,
    Vp8,
    Ffv1,
}

/// What the header of a file says about its first video track.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoTrack {
    /// How the packets are coded.
    pub codec: Codec,
    /// The codec's setup record, without a box header: `avcC`, `hvcC`, `av1C`
    /// or `vpcC`, or FFV1's configuration record. It may be empty.
    pub setup: Vec<u8>,
    /// The unit of all times.
    pub time_base: TimeBase,
    /// How long one frame is shown, in nanoseconds, if the header says so.
    pub frame_nanoseconds: Option<u64>,
    /// The size of the pictures, if the container is one that some codec
    /// depends on for it: FFV1 in Matroska.
    pub stated_size: Option<PixelSize>,
    /// How wide a pixel is shown for its height, as two numbers, if the container says so.
    pub pixel_aspect: Option<PixelSize>,
    /// The colour the container states. The video may state it as well.
    pub colour: ContainerColour,
    /// Bytes that every packet starts with and the file leaves out.
    pub(crate) prefix: Vec<u8>,
}

/// The size of a picture in pixels, or of a pixel in any unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelSize {
    pub width: u32,
    pub height: u32,
}

impl PixelSize {
    /// The smallest size with the same proportions. `None` if a side is 0 or does not fit.
    pub(crate) fn reduced(width: u64, height: u64) -> Option<Self> {
        let (mut divisor, mut rest) = (width, height);
        while rest != 0 {
            (divisor, rest) = (rest, divisor % rest);
        }
        if width == 0 || height == 0 {
            return None;
        }
        Some(Self {
            width: u32::try_from(width / divisor).ok()?,
            height: u32::try_from(height / divisor).ok()?,
        })
    }
}

/// A unit of time in seconds, as a fraction. Neither part is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeBase {
    pub numerator: u32,
    pub denominator: u32,
}

/// One packet: the data of one frame, or of one shown frame and hidden ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Where its data starts in the file.
    pub offset: u64,
    /// How many bytes the file holds of it.
    pub size: u32,
    /// When it is shown, in units of the time base.
    pub time: i64,
    /// How long it is shown, if the file says so.
    pub duration: Option<i64>,
    /// The container calls it a point where decoding can start.
    pub is_keyframe: bool,
}

/// The colour a container states, in the code points of ITU-T H.273. Often it
/// states nothing, and the video itself does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContainerColour {
    pub primaries: Option<u8>,
    pub transfer: Option<u8>,
    pub matrix: Option<u8>,
    pub is_full_range: Option<bool>,
    /// `chroma_sample_loc_type`.
    pub chroma_location: Option<u8>,
    pub mastering_display: Option<MasteringDisplay>,
    pub content_light: Option<ContentLight>,
}

/// The display the video was mastered on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MasteringDisplay {
    pub red: Chromaticity,
    pub green: Chromaticity,
    pub blue: Chromaticity,
    pub white: Chromaticity,
    /// In cd/m2.
    pub max_luminance: f64,
    /// In cd/m2.
    pub min_luminance: f64,
}

/// A CIE 1931 chromaticity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chromaticity {
    pub x: f64,
    pub y: f64,
}

/// How bright the video gets, in cd/m2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentLight {
    /// The brightest sample.
    pub max_content: u32,
    /// The average of the brightest frame.
    pub max_frame_average: u32,
}

impl MasteringDisplay {
    /// From x and y of red, green, blue and white in turn.
    pub(crate) fn new(coordinates: [f64; 8], max_luminance: f64, min_luminance: f64) -> Self {
        let [
            red_x,
            red_y,
            green_x,
            green_y,
            blue_x,
            blue_y,
            white_x,
            white_y,
        ] = coordinates;
        let at = |x, y| Chromaticity { x, y };
        Self {
            red: at(red_x, red_y),
            green: at(green_x, green_y),
            blue: at(blue_x, blue_y),
            white: at(white_x, white_y),
            max_luminance,
            min_luminance,
        }
    }
}

//! `MatroskaTrack`: what a video track's `TrackEntry` says.

use crate::demux_error::DemuxError;
use crate::matroska::element;
use crate::matroska::element::Element;
use crate::matroska::ids;
use crate::video_track::Codec;
use crate::video_track::ContainerColour;
use crate::video_track::ContentLight;
use crate::video_track::MasteringDisplay;
use crate::video_track::PixelSize;

const TYPE_VIDEO: u64 = 1;
/// The longest prefix that is put back in front of every packet.
const MAX_PREFIX: usize = 4096;

#[derive(Debug)]
pub struct MatroskaTrack {
    pub number: u64,
    pub codec: Codec,
    pub setup: Vec<u8>,
    /// In nanoseconds.
    pub default_duration: u64,
    pub size: Option<PixelSize>,
    /// The size of one pixel, in any unit.
    pub pixel_aspect: Option<PixelSize>,
    pub colour: ContainerColour,
    pub prefix: Vec<u8>,
}

impl MatroskaTrack {
    /// Parses a `TrackEntry`. `None` if it is not a video track.
    ///
    /// # Errors
    /// If an element is damaged, or the track needs something this crate does
    /// not do.
    pub fn parse(data: &[u8]) -> Result<Option<Self>, DemuxError> {
        let children = element::elements(data)?;
        let number = |id, default| element::last(&children, id).map_or(default, element::unsigned);
        if number(ids::TRACK_TYPE, 0) != TYPE_VIDEO {
            return Ok(None);
        }
        let codec = match element::last(&children, ids::CODEC_ID).map(element::text) {
            Some(b"V_MPEG4/ISO/AVC") => Codec::H264,
            Some(b"V_MPEGH/ISO/HEVC") => Codec::Hevc,
            Some(b"V_AV1") => Codec::Av1,
            Some(b"V_VP9") => Codec::Vp9,
            Some(b"V_VP8") => Codec::Vp8,
            Some(b"V_FFV1") => Codec::Ffv1,
            other => {
                let name = String::from_utf8_lossy(other.unwrap_or_default()).into_owned();
                return Err(DemuxError::not_supported(format!("the codec {name}")));
            }
        };
        let scale =
            element::last(&children, ids::TRACK_TIMESTAMP_SCALE).map_or(1.0, element::float);
        #[expect(clippy::float_cmp, reason = "exactly 1 is what files write")]
        if scale != 1.0 || number(ids::CODEC_DELAY, 0) != 0 {
            return Err(DemuxError::not_supported("a track with its own time scale"));
        }
        let video = match element::last(&children, ids::VIDEO) {
            Some(video) => element::elements(video)?,
            None => Vec::new(),
        };
        for id in [
            ids::PIXEL_CROP_TOP,
            ids::PIXEL_CROP_BOTTOM,
            ids::PIXEL_CROP_LEFT,
            ids::PIXEL_CROP_RIGHT,
        ] {
            if element::last(&video, id).is_some_and(|crop| element::unsigned(crop) != 0) {
                return Err(DemuxError::not_supported("cropping by the container"));
            }
        }
        let length = |id| {
            let length = element::last(&video, id).map(element::unsigned)?;
            u32::try_from(length).ok()
        };
        let size = length(ids::PIXEL_WIDTH).zip(length(ids::PIXEL_HEIGHT));
        let colour = match element::last(&video, ids::COLOUR) {
            Some(colour) => read_colour(&element::elements(colour)?)?,
            None => ContainerColour::default(),
        };
        Ok(Some(Self {
            number: number(ids::TRACK_NUMBER, 0),
            codec,
            setup: element::last(&children, ids::CODEC_PRIVATE)
                .unwrap_or_default()
                .to_vec(),
            default_duration: number(ids::DEFAULT_DURATION, 0),
            size: size.map(|(width, height)| PixelSize { width, height }),
            pixel_aspect: size.and_then(|size| pixel_aspect(&video, size)),
            colour,
            prefix: read_prefix(&children)?,
        }))
    }
}

/// What the size on the screen makes of a pixel. Left out, it is the size in pixels.
fn pixel_aspect(video: &[Element<'_>], (width, height): (u32, u32)) -> Option<PixelSize> {
    /// The unit of a file that does not know. Those above have no meaning.
    const UNKNOWN: u64 = 4;
    let number = |id| element::last(video, id).map(element::unsigned);
    if number(ids::DISPLAY_UNIT).is_some_and(|unit| unit >= UNKNOWN) {
        return None;
    }
    let shown = |id, pixels: u32| number(id).unwrap_or(pixels.into());
    let across = shown(ids::DISPLAY_WIDTH, width).checked_mul(height.into())?;
    let down = shown(ids::DISPLAY_HEIGHT, height).checked_mul(width.into())?;
    PixelSize::reduced(across, down)
}

/// The bytes that header stripping, an old mkvmerge default, left out of every
/// packet. Any other encoding is not supported.
fn read_prefix(children: &[Element<'_>]) -> Result<Vec<u8>, DemuxError> {
    let Some(encodings) = element::last(children, ids::CONTENT_ENCODINGS) else {
        return Ok(Vec::new());
    };
    let encodings = element::elements(encodings)?;
    let mut entries = encodings
        .iter()
        .filter(|entry| entry.id == ids::CONTENT_ENCODING);
    let Some(entry) = entries.next() else {
        return Ok(Vec::new());
    };
    let not_supported = || DemuxError::not_supported("a compressed or encrypted track");
    if entries.next().is_some() {
        return Err(not_supported());
    }
    let encoding = element::elements(entry.data)?;
    let number = |id, default| element::last(&encoding, id).map_or(default, element::unsigned);
    let compression =
        element::last(&encoding, ids::CONTENT_COMPRESSION).ok_or_else(not_supported)?;
    let compression = element::elements(compression)?;
    let algorithm =
        element::last(&compression, ids::CONTENT_COMP_ALGO).map_or(0, element::unsigned);
    if number(ids::CONTENT_ENCODING_SCOPE, 1) != 1
        || number(ids::CONTENT_ENCODING_TYPE, 0) != 0
        || algorithm != 3
    {
        return Err(not_supported());
    }
    let prefix = element::last(&compression, ids::CONTENT_COMP_SETTINGS).unwrap_or_default();
    if prefix.len() > MAX_PREFIX {
        return Err(not_supported());
    }
    Ok(prefix.to_vec())
}

fn read_colour(children: &[Element<'_>]) -> Result<ContainerColour, DemuxError> {
    let number = |id| element::last(children, id).map(element::unsigned);
    let code = |id| number(id).and_then(|value| u8::try_from(value).ok());
    let light = |id| number(id).and_then(|value| u32::try_from(value).ok());
    let mastering_display = match element::last(children, ids::MASTERING_METADATA) {
        Some(data) => read_mastering(&element::elements(data)?),
        None => None,
    };
    Ok(ContainerColour {
        primaries: code(ids::PRIMARIES),
        transfer: code(ids::TRANSFER_CHARACTERISTICS),
        matrix: code(ids::MATRIX_COEFFICIENTS),
        is_full_range: match number(ids::RANGE) {
            Some(1) => Some(false),
            Some(2) => Some(true),
            _ => None,
        },
        // 1 is on the luma sample, 2 is halfway to the next one.
        chroma_location: match (
            number(ids::CHROMA_SITING_HORIZONTAL),
            number(ids::CHROMA_SITING_VERTICAL),
        ) {
            (Some(1), Some(2)) => Some(0),
            (Some(2), Some(2)) => Some(1),
            (Some(1), Some(1)) => Some(2),
            (Some(2), Some(1)) => Some(3),
            _ => None,
        },
        mastering_display,
        content_light: light(ids::MAX_CONTENT_LIGHT)
            .zip(light(ids::MAX_FRAME_AVERAGE_LIGHT))
            .map(|(max_content, max_frame_average)| ContentLight {
                max_content,
                max_frame_average,
            }),
    })
}

/// `None` unless all ten values are there.
fn read_mastering(children: &[Element<'_>]) -> Option<MasteringDisplay> {
    let mut values = [0.0; 10];
    for (id, value) in (ids::FIRST_MASTERING_VALUE..).zip(&mut values) {
        *value = element::last(children, id).map(element::float)?;
    }
    let [coordinates @ .., max_luminance, min_luminance] = values;
    Some(MasteringDisplay::new(
        coordinates,
        max_luminance,
        min_luminance,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An element whose id and size take a byte or two.
    fn element(id: &[u8], data: &[u8]) -> Vec<u8> {
        let size = u8::try_from(data.len()).expect("small");
        assert!(size < 127, "one size byte");
        [id, &[0x80 | size], data].concat()
    }

    /// A video track of AV1 with more elements after the usual ones.
    fn track(more: &[u8]) -> Vec<u8> {
        [
            element(&[0xD7], &[7]),
            element(&[0x83], &[1]),
            element(&[0x86], b"V_AV1"),
            more.to_vec(),
        ]
        .concat()
    }

    fn encoding(algorithm: u8) -> Vec<u8> {
        let settings = [
            element(&[0x42, 0x54], &[algorithm]),
            element(&[0x42, 0x55], b"Hel"),
        ]
        .concat();
        let encoding = element(&[0x62, 0x40], &element(&[0x50, 0x34], &settings));
        element(&[0x6D, 0x80], &encoding)
    }

    #[test]
    fn stripped_headers_are_kept_and_compression_is_refused() {
        let found = MatroskaTrack::parse(&track(&encoding(3)));
        let found = found.expect("readable").expect("a video track");
        assert_eq!((found.number, found.prefix), (7, b"Hel".to_vec()));
        for algorithm in [0, 1, 2] {
            let refused = MatroskaTrack::parse(&track(&encoding(algorithm)));
            assert!(
                matches!(refused, Err(DemuxError::NotSupported(_))),
                "algorithm {algorithm}"
            );
        }
    }

    #[test]
    fn cropping_is_refused() {
        let video = element(&[0xE0], &element(&[0x54, 0xBB], &[2]));
        let refused = MatroskaTrack::parse(&track(&video));
        assert!(matches!(refused, Err(DemuxError::NotSupported(_))));
    }

    #[test]
    fn the_picture_size_is_read() {
        let sizes = [element(&[0xB0], &[2, 0x80]), element(&[0xBA], &[1, 0x68])];
        let video = element(&[0xE0], &sizes.concat());
        let found = MatroskaTrack::parse(&track(&video));
        let found = found.expect("readable").expect("a video track");
        let size = PixelSize {
            width: 640,
            height: 360,
        };
        assert_eq!(found.size, Some(size));
    }

    #[test]
    fn the_shape_of_pixels_comes_from_the_size_on_the_screen() {
        let shape = |more: &[Vec<u8>]| {
            let sizes = [element(&[0xB0], &[2, 0xD0]), element(&[0xBA], &[1, 0xE0])];
            let video = element(&[0xE0], &[sizes.concat(), more.concat()].concat());
            let found = MatroskaTrack::parse(&track(&video));
            let found = found.expect("readable").expect("a video track");
            found.pixel_aspect.map(|size| (size.width, size.height))
        };
        // 720 by 480, shown as 16 by 9.
        let (width, height) = (element(&[0x54, 0xB0], &[16]), element(&[0x54, 0xBA], &[9]));
        let wide = [width, height.clone()];
        let unit = |unit| [&wide[..], &[element(&[0x54, 0xB2], &[unit])]].concat();
        assert_eq!(shape(&[]), Some((1, 1)), "no other size");
        assert_eq!(shape(&wide), Some((32, 27)), "a wide DVD");
        assert_eq!(shape(&unit(3)), Some((32, 27)), "a ratio");
        assert_eq!(shape(&unit(4)), None, "unknown");
        assert_eq!(shape(&unit(5)), None, "a unit without meaning");
        let nothing = [element(&[0x54, 0xB0], &[0]), height.clone()];
        assert_eq!(shape(&nothing), None, "a width of 0");
        let huge = [element(&[0x54, 0xB0], &[0xFF; 8]), height];
        assert_eq!(shape(&huge), None, "a width that does not fit");
    }

    #[test]
    fn other_tracks_are_passed_over() {
        let audio = element(&[0x83], &[2]);
        assert!(MatroskaTrack::parse(&audio).expect("readable").is_none());
    }
}

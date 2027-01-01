//! `SampleEntry`: how a video track is coded, from its `stsd` box.

use crate::byte_cursor::ByteCursor;
use crate::demux_error::DemuxError;
use crate::mp4::boxes;
use crate::video_track::Codec;
use crate::video_track::ContainerColour;
use crate::video_track::ContentLight;
use crate::video_track::MasteringDisplay;
use crate::video_track::PixelSize;

/// The fixed fields of a visual sample entry, before its boxes.
const FIXED_FIELDS: usize = 78;

/// Where the width is in them. The height follows.
const WIDTH_PLACE: usize = 24;

#[derive(Debug)]
pub struct SampleEntry {
    pub codec: Codec,
    pub setup: Vec<u8>,
    /// The width and height of the pictures.
    pub size: (u16, u16),
    /// The size of one pixel, in any unit.
    pub pixel_aspect: Option<PixelSize>,
    pub colour: ContainerColour,
}

impl SampleEntry {
    /// Parses an `stsd` payload.
    ///
    /// # Errors
    /// If it is damaged, or needs something this crate does not do.
    pub fn parse(stsd: &[u8]) -> Result<Self, DemuxError> {
        let mut cursor = ByteCursor::new(stsd);
        cursor.skip(8).map_err(boxes::truncated("stsd"))?;
        let entries = boxes::children(cursor.rest())?;
        let [entry] = entries.as_slice() else {
            return Err(DemuxError::not_supported(
                "a track whose coding changes partway",
            ));
        };
        let (codec, setup) = match &entry.kind {
            b"avc1" | b"avc3" => (Codec::H264, b"avcC"),
            b"hvc1" | b"hev1" => (Codec::Hevc, b"hvcC"),
            b"av01" => (Codec::Av1, b"av1C"),
            b"vp09" => (Codec::Vp9, b"vpcC"),
            other => {
                let name = String::from_utf8_lossy(other).into_owned();
                return Err(DemuxError::not_supported(format!("the codec {name}")));
            }
        };
        let details = entry
            .payload
            .get(FIXED_FIELDS..)
            .ok_or_else(|| DemuxError::invalid(boxes::MP4, "a short sample entry"))?;
        if boxes::child(details, b"clap")?.is_some() {
            return Err(DemuxError::not_supported("cropping by the container"));
        }
        let pixels = |place: usize| {
            let bytes = entry.payload.get(place..).and_then(<[u8]>::first_chunk);
            bytes.map_or(0, |bytes| u16::from_be_bytes(*bytes))
        };
        Ok(Self {
            codec,
            setup: boxes::child(details, setup)?.unwrap_or_default().to_vec(),
            size: (pixels(WIDTH_PLACE), pixels(WIDTH_PLACE + 2)),
            pixel_aspect: read_pixel_aspect(details)?,
            colour: read_colour(details)?,
        })
    }
}

/// The shape of the pixels. It is only a hint, so a damaged box counts as none.
fn read_pixel_aspect(details: &[u8]) -> Result<Option<PixelSize>, DemuxError> {
    let sizes = boxes::child(details, b"pasp")?.and_then(two_numbers);
    Ok(sizes.and_then(|(width, height)| PixelSize::reduced(width.into(), height.into())))
}

fn two_numbers(data: &[u8]) -> Option<(u32, u32)> {
    let mut cursor = ByteCursor::new(data);
    Some((cursor.u32().ok()?, cursor.u32().ok()?))
}

fn read_colour(details: &[u8]) -> Result<ContainerColour, DemuxError> {
    let mut colour = ContainerColour::default();
    // There may be several: ICC profiles besides the code points.
    let found = boxes::children(details)?;
    for colr in found.iter().filter(|found| &found.kind == b"colr") {
        let error = boxes::truncated("colr");
        let mut cursor = ByteCursor::new(colr.payload);
        let kind = cursor.fourcc().map_err(&error)?;
        if matches!(&kind, b"nclx" | b"nclc") {
            let mut code = || cursor.u16().map(|value| u8::try_from(value).ok());
            colour.primaries = code().map_err(&error)?;
            colour.transfer = code().map_err(&error)?;
            colour.matrix = code().map_err(&error)?;
            if &kind == b"nclx" {
                colour.is_full_range = Some(cursor.u8().map_err(&error)? & 0x80 != 0);
            }
        }
    }
    if let Some(mdcv) = boxes::child(details, b"mdcv")? {
        let error = boxes::truncated("mdcv");
        let mut cursor = ByteCursor::new(mdcv);
        let mut coordinates = [0.0; 8];
        // Stored as green, blue, red, white.
        for index in [2, 3, 4, 5, 0, 1, 6, 7] {
            coordinates[index] = f64::from(cursor.u16().map_err(&error)?) / 50_000.0;
        }
        colour.mastering_display = Some(MasteringDisplay::new(
            coordinates,
            f64::from(cursor.u32().map_err(&error)?) / 10_000.0,
            f64::from(cursor.u32().map_err(&error)?) / 10_000.0,
        ));
    }
    if let Some(clli) = boxes::child(details, b"clli")? {
        let error = boxes::truncated("clli");
        let mut cursor = ByteCursor::new(clli);
        colour.content_light = Some(ContentLight {
            max_content: cursor.u16().map_err(&error)?.into(),
            max_frame_average: cursor.u16().map_err(&error)?.into(),
        });
    }
    Ok(colour)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_icc_profile_does_not_hide_the_colour() {
        let mut details = vec![0, 0, 0, 13, b'c', b'o', b'l', b'r'];
        details.extend(b"prof?");
        details.extend([0, 0, 0, 19, b'c', b'o', b'l', b'r']);
        details.extend(b"nclx");
        details.extend([0, 9, 0, 16, 0, 9, 0x80]);
        let colour = read_colour(&details).expect("readable");
        assert_eq!(
            (colour.primaries, colour.transfer, colour.matrix),
            (Some(9), Some(16), Some(9))
        );
        assert_eq!(colour.is_full_range, Some(true));
    }

    #[test]
    fn a_damaged_shape_of_pixels_counts_as_none() {
        let pasp = |numbers: &[u32]| {
            let size = u32::try_from(8 + 4 * numbers.len()).expect("small");
            let mut data = [size.to_be_bytes(), *b"pasp"].concat();
            data.extend(numbers.iter().flat_map(|number| number.to_be_bytes()));
            let found = read_pixel_aspect(&data).expect("no reason to refuse the file");
            found.map(|size| (size.width, size.height))
        };
        assert_eq!(pasp(&[64, 54]), Some((32, 27)), "a usual one");
        assert_eq!(pasp(&[u32::MAX, 1]), Some((u32::MAX, 1)), "a large one");
        for wrong in [&[0, 1][..], &[1, 0], &[0, 0], &[1], &[]] {
            assert_eq!(pasp(wrong), None, "{wrong:?}");
        }
    }
}

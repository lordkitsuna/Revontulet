//! `SampleEntry`: how a video track is coded, from its `stsd` box.

use crate::byte_cursor::ByteCursor;
use crate::demux_error::DemuxError;
use crate::mp4::boxes;
use crate::video_track::Codec;
use crate::video_track::ContainerColour;
use crate::video_track::ContentLight;
use crate::video_track::MasteringDisplay;

/// The fixed fields of a visual sample entry, before its boxes.
const FIXED_FIELDS: usize = 78;

#[derive(Debug)]
pub struct SampleEntry {
    pub codec: Codec,
    pub setup: Vec<u8>,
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
        Ok(Self {
            codec,
            setup: boxes::child(details, setup)?.unwrap_or_default().to_vec(),
            colour: read_colour(details)?,
        })
    }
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
}

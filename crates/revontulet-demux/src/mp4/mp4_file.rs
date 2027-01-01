//! `Mp4File`: the first video track of an MP4 file, with its packets.

use std::io::Read;
use std::io::Seek;

use crate::byte_cursor::ByteCursor;
use crate::demux_error::DemuxError;
use crate::mp4::boxes;
use crate::mp4::boxes::MP4;
use crate::mp4::edit_list::EditList;
use crate::mp4::sample_entry::SampleEntry;
use crate::mp4::sample_table::SampleTable;
use crate::video_track::Packet;
use crate::video_track::PixelSize;
use crate::video_track::TimeBase;
use crate::video_track::VideoTrack;

/// The largest `moov` box read.
const MOOV_LIMIT: u64 = 1024 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Mp4File {
    pub(crate) track: VideoTrack,
    /// In the order they are decoded.
    pub(crate) packets: Vec<Packet>,
    /// The width and height in pixels.
    coded_size: (u16, u16),
}

impl Mp4File {
    pub(crate) fn read<R: Read + Seek>(reader: &mut R, file_size: u64) -> Result<Self, DemuxError> {
        let moov = boxes::find_file_box(reader, file_size, b"moov")?
            .ok_or_else(|| DemuxError::invalid(MP4, "no moov box"))?;
        let moov = boxes::read_payload(reader, &moov, MOOV_LIMIT)?;
        if boxes::child(&moov, b"mvex")?.is_some() {
            return Err(DemuxError::not_supported("a fragmented MP4 file"));
        }
        let movie_scale = match boxes::child(&moov, b"mvhd")? {
            Some(mvhd) => time_scale(mvhd, "mvhd")?,
            None => return Err(DemuxError::invalid(MP4, "no movie header")),
        };
        for found in boxes::children(&moov)? {
            if &found.kind == b"trak"
                && let Some(mdia) = boxes::child(found.payload, b"mdia")?
                && is_video(mdia)?
            {
                let edits = boxes::descend(found.payload, &[b"edts", b"elst"])?;
                let mut file = read_video(mdia, edits, movie_scale, file_size)?;
                if let Some(header) = boxes::child(found.payload, b"tkhd")? {
                    let aspect = &mut file.track.pixel_aspect;
                    *aspect = aspect.or_else(|| shown_aspect(header, file.coded_size));
                }
                return Ok(file);
            }
        }
        Err(DemuxError::not_supported("a file without video"))
    }
}

fn is_video(mdia: &[u8]) -> Result<bool, DemuxError> {
    let handler = boxes::child(mdia, b"hdlr")?.and_then(|hdlr| hdlr.get(8..12));
    Ok(handler == Some(b"vide"))
}

fn read_video(
    mdia: &[u8],
    edits: Option<&[u8]>,
    movie_scale: u32,
    file_size: u64,
) -> Result<Mp4File, DemuxError> {
    let missing = |name: &str| DemuxError::invalid(MP4, format!("a track without {name}"));
    let mdhd = boxes::child(mdia, b"mdhd")?.ok_or_else(|| missing("a header"))?;
    let scale = time_scale(mdhd, "mdhd")?;
    let stbl =
        boxes::descend(mdia, &[b"minf", b"stbl"])?.ok_or_else(|| missing("sample tables"))?;
    let stsd = boxes::child(stbl, b"stsd")?.ok_or_else(|| missing("a description"))?;
    let entry = SampleEntry::parse(stsd)?;
    let mut packets = SampleTable::parse(stbl)?.packets(file_size)?;
    if let Some(elst) = edits {
        EditList::parse(elst, scale, movie_scale)?.apply(&mut packets)?;
    }
    Ok(Mp4File {
        track: VideoTrack {
            codec: entry.codec,
            setup: entry.setup,
            time_base: TimeBase {
                numerator: 1,
                denominator: scale,
            },
            frame_nanoseconds: None,
            stated_size: None,
            pixel_aspect: entry.pixel_aspect,
            colour: entry.colour,
            prefix: Vec::new(),
        },
        packets,
        coded_size: entry.size,
    })
}

/// What the size on the screen makes of a pixel, if it is not the size in pixels. That is how
/// files without a `pasp` box say it.
fn shown_aspect(tkhd: &[u8], (width, height): (u16, u16)) -> Option<PixelSize> {
    // Version and flags, times, track and duration. Then layer, volume and a matrix.
    let times = if tkhd.first() == Some(&1) { 32 } else { 20 };
    let mut cursor = ByteCursor::new(tkhd);
    cursor.skip(4 + times + 16 + 36).ok()?;
    // Both have 16 bits after the point.
    let (shown_width, shown_height) = (cursor.u32().ok()?, cursor.u32().ok()?);
    let across = u64::from(shown_width) * u64::from(height);
    let down = u64::from(shown_height) * u64::from(width);
    PixelSize::reduced(across, down).filter(|size| size.width != size.height)
}

/// Units per second, from an `mvhd` or `mdhd` box.
fn time_scale(header: &[u8], name: &'static str) -> Result<u32, DemuxError> {
    let error = boxes::truncated(name);
    let mut cursor = ByteCursor::new(header);
    let version = cursor.u8().map_err(&error)?;
    // Flags, then the times of creation and change.
    let times = if version == 1 { 16 } else { 8 };
    cursor.skip(3 + times).map_err(&error)?;
    match cursor.u32().map_err(&error)? {
        0 => Err(DemuxError::invalid(MP4, "a time scale of 0")),
        scale => Ok(scale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_on_the_screen_gives_the_shape_of_pixels() {
        let header = |version: u8, size: [u32; 2]| {
            let times = if version == 1 { 32 } else { 20 };
            let mut data = vec![0; 4 + times + 16 + 36];
            data[0] = version;
            data.extend(size.iter().flat_map(|side| (side << 16).to_be_bytes()));
            data
        };
        let shape =
            |header: &[u8]| shown_aspect(header, (720, 480)).map(|size| (size.width, size.height));
        for version in [0, 1] {
            let wide = header(version, [1280, 720]);
            assert_eq!(shape(&wide), Some((32, 27)), "version {version}");
            assert_eq!(shape(&header(version, [720, 480])), None, "the same size");
            assert_eq!(shape(&header(version, [0, 480])), None, "no width");
            assert_eq!(shape(&wide[..wide.len() - 1]), None, "cut off");
        }
    }
}

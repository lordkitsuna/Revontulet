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
use crate::video_track::TimeBase;
use crate::video_track::VideoTrack;

/// The largest `moov` box read.
const MOOV_LIMIT: u64 = 1024 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct Mp4File {
    pub(crate) track: VideoTrack,
    /// In the order they are decoded.
    pub(crate) packets: Vec<Packet>,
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
                return read_video(mdia, edits, movie_scale, file_size);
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
            colour: entry.colour,
            prefix: Vec::new(),
        },
        packets,
    })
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

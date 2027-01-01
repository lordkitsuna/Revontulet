//! `MatroskaFile`: a file's header, and where its packets start.

use std::io::Read;
use std::io::Seek;

use crate::demux_error::DemuxError;
use crate::matroska::ebml_reader::EbmlReader;
use crate::matroska::ebml_reader::MATROSKA;
use crate::matroska::element;
use crate::matroska::ids;
use crate::matroska::matroska_track::MatroskaTrack;
use crate::matroska::packet_walk::PacketWalk;
use crate::matroska::segment_layout::SegmentLayout;
use crate::video_track::Packet;
use crate::video_track::TimeBase;
use crate::video_track::VideoTrack;

/// The largest header element read.
const ELEMENT_LIMIT: u64 = 64 * 1024 * 1024;
const NANOSECONDS: u32 = 1_000_000_000;
/// What a file that states no time scale, or 0, means.
const DEFAULT_TIME_SCALE: u64 = 1_000_000;

#[derive(Debug)]
pub(crate) struct MatroskaFile {
    pub(crate) track: VideoTrack,
    /// The number that the video's blocks carry.
    track_number: u64,
    first_cluster: Option<u64>,
    segment_end: u64,
}

impl MatroskaFile {
    pub(crate) fn read<R: Read + Seek>(reader: &mut R, file_size: u64) -> Result<Self, DemuxError> {
        let mut ebml = EbmlReader::new(reader, file_size);
        let layout = SegmentLayout::read(&mut ebml)?;
        let time_scale = match layout.first(ids::INFO) {
            Some(info) => {
                let data = ebml.data(info, ELEMENT_LIMIT)?;
                element::last(&element::elements(&data)?, ids::TIMESTAMP_SCALE)
                    .map(element::unsigned)
                    .filter(|scale| *scale != 0)
            }
            None => None,
        };
        let time_scale = u32::try_from(time_scale.unwrap_or(DEFAULT_TIME_SCALE))
            .ok()
            .filter(|scale| *scale <= NANOSECONDS)
            .ok_or_else(|| DemuxError::invalid(MATROSKA, "a senseless time scale"))?;
        let track = first_video_track(&mut ebml, &layout)?;
        Ok(Self {
            track: VideoTrack {
                codec: track.codec,
                setup: track.setup,
                time_base: TimeBase {
                    numerator: time_scale,
                    denominator: NANOSECONDS,
                },
                frame_nanoseconds: Some(track.default_duration).filter(|time| *time > 0),
                stated_size: track.size,
                pixel_aspect: track.pixel_aspect,
                colour: track.colour,
                prefix: track.prefix,
            },
            track_number: track.number,
            first_cluster: layout.first_cluster,
            segment_end: layout.segment_end,
        })
    }

    pub(crate) fn list_packets<R: Read + Seek>(
        &self,
        reader: &mut R,
        file_size: u64,
    ) -> Result<Vec<Packet>, DemuxError> {
        let unit = u64::from(self.track.time_base.numerator);
        let default_duration = self
            .track
            .frame_nanoseconds
            .and_then(|time| i64::try_from(time.saturating_add(unit / 2) / unit).ok())
            .filter(|duration| *duration > 0);
        let ebml = EbmlReader::new(reader, file_size);
        let walk = PacketWalk::new(ebml, self.track_number, default_duration);
        match self.first_cluster {
            Some(first) => walk.run(first, self.segment_end),
            None => Ok(Vec::new()),
        }
    }
}

fn first_video_track<R: Read + Seek>(
    ebml: &mut EbmlReader<'_, R>,
    layout: &SegmentLayout,
) -> Result<MatroskaTrack, DemuxError> {
    let tracks = layout
        .first(ids::TRACKS)
        .ok_or_else(|| DemuxError::invalid(MATROSKA, "no tracks"))?;
    let data = ebml.data(tracks, ELEMENT_LIMIT)?;
    for entry in element::elements(&data)? {
        if entry.id == ids::TRACK_ENTRY
            && let Some(track) = MatroskaTrack::parse(entry.data)?
        {
            return Ok(track);
        }
    }
    Err(DemuxError::not_supported("a file without video"))
}

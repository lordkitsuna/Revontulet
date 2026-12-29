//! `VideoIndex`: the packets of a video that this project reads itself.

use std::io::Read;
use std::io::Seek;

use revontulet_demux::DemuxError;
use revontulet_demux::Packet;
use revontulet_demux::VideoFile;

use crate::frame_index;
use crate::frame_index::FrameIndex;
use crate::index_cache;
use crate::index_cache::Kept;
use crate::packet_format::PacketFormat;

/// Change this when `revontulet-demux` or this file lists packets differently.
pub(crate) const VERSION: &str = "revontulet-demux 2";

/// Enough of a keyframe to see all that comes before the picture data.
const KEYFRAME_START: u32 = 65_536;

/// Numbers per packet in a kept index.
const FIELDS: usize = 5;

/// The packets of a video, and what its keyframes say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VideoIndex {
    /// In the order they are decoded. Only those are marked as keyframes at
    /// which our decoders can start.
    pub(crate) packets: Vec<Packet>,
    /// Positions of packets that show no frame, rising. VP8 has them.
    pub(crate) hidden: Vec<usize>,
    /// A keyframe asks for film grain. AV1 says so elsewhere.
    pub(crate) has_film_grain: bool,
}

impl VideoIndex {
    /// Lists the packets and looks into each keyframe.
    pub(crate) fn build<R: Read + Seek>(
        file: &mut VideoFile<R>,
        format: &PacketFormat,
    ) -> Result<Self, DemuxError> {
        let mut packets = file.list_packets()?;
        let mut has_film_grain = false;
        let mut start = Vec::new();
        for packet in packets.iter_mut().filter(|packet| packet.is_keyframe) {
            file.read_packet_start(packet, KEYFRAME_START, &mut start)?;
            let details = format.keyframe_details(&start);
            packet.is_keyframe = details.is_start;
            has_film_grain |= details.has_film_grain;
        }
        let mut hidden = Vec::new();
        if format.may_hide_packets() {
            for (position, packet) in packets.iter().enumerate() {
                file.read_packet_start(packet, 1, &mut start)?;
                if format.is_hidden(&start) {
                    hidden.push(position);
                }
            }
        }
        Ok(Self {
            packets,
            hidden,
            has_film_grain,
        })
    }

    /// Positions of the packets that show a frame, one each.
    pub(crate) fn shown(&self) -> impl Iterator<Item = usize> {
        (0..self.packets.len()).filter(|position| self.hidden.binary_search(position).is_err())
    }

    /// The frames in the order they are shown. `None` if the packets do not
    /// tell which frames come out of the decoder.
    pub(crate) fn frames(&self) -> Option<FrameIndex> {
        let shown = self.shown().map(|position| &self.packets[position]);
        let packets = shown.map(|packet| frame_index::Packet {
            time: Some(packet.time),
            duration: packet.duration,
            is_keyframe: packet.is_keyframe,
            is_discarded: false,
        });
        FrameIndex::from_packets(&packets.collect::<Vec<_>>())
    }
}

impl Kept for VideoIndex {
    fn write(&self, text: &mut String) {
        index_cache::write_line(text, "grain", [self.has_film_grain.into()].into_iter());
        let hidden = self.hidden.iter();
        let hidden =
            hidden.map(|&position| i64::try_from(position).expect("memory holds them all"));
        index_cache::write_line(text, "hidden", hidden);
        let numbers = self.packets.iter().flat_map(|packet| {
            [
                i64::try_from(packet.offset).expect("no file is that long"),
                packet.size.into(),
                packet.time,
                packet.duration.unwrap_or(0),
                packet.is_keyframe.into(),
            ]
        });
        index_cache::write_line(text, "packets", numbers);
    }

    fn read<'text>(lines: &mut impl Iterator<Item = &'text str>) -> Option<Self> {
        let grain = index_cache::read_line(lines.next()?, "grain")?;
        let hidden = index_cache::read_line(lines.next()?, "hidden")?;
        let hidden = hidden
            .into_iter()
            .map(|position| usize::try_from(position).ok());
        let hidden: Vec<usize> = hidden.collect::<Option<_>>()?;
        let numbers = index_cache::read_line(lines.next()?, "packets")?;
        let (fields, []) = numbers.as_chunks::<FIELDS>() else {
            return None;
        };
        let mut packets = Vec::with_capacity(fields.len());
        for &[offset, size, time, duration, is_keyframe] in fields {
            packets.push(Packet {
                offset: u64::try_from(offset).ok()?,
                size: u32::try_from(size).ok()?,
                time,
                duration: (duration > 0).then_some(duration),
                is_keyframe: is_keyframe != 0,
            });
        }
        Some(Self {
            packets,
            hidden,
            has_film_grain: *grain.first()? != 0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_survives_being_kept() {
        let packet = |time, is_keyframe| Packet {
            offset: 1 << 40,
            size: 7,
            time,
            duration: (time > 0).then_some(41),
            is_keyframe,
        };
        let index = VideoIndex {
            packets: vec![packet(-2, true), packet(40, false)],
            hidden: vec![1],
            has_film_grain: true,
        };
        let mut text = String::new();
        index.write(&mut text);
        assert_eq!(VideoIndex::read(&mut text.lines()), Some(index));
        let cut = text.trim_end().rsplit_once(' ').expect("fields").0;
        assert_eq!(VideoIndex::read(&mut cut.lines()), None, "a field short");
    }
}

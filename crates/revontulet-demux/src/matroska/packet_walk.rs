//! `PacketWalk`: finds every packet of one track. Only headers are read; the
//! packets' data is skipped.

use std::io::Read;
use std::io::Seek;

use crate::demux_error::DemuxError;
use crate::matroska::block_header;
use crate::matroska::block_header::BlockHeader;
use crate::matroska::ebml_reader::EbmlReader;
use crate::matroska::ebml_reader::ElementHeader;
use crate::matroska::ebml_reader::MATROSKA;
use crate::matroska::element;
use crate::matroska::ids;
use crate::video_file::MAX_PACKET;
use crate::video_file::MAX_PACKETS;
use crate::video_track::Packet;

pub(crate) struct PacketWalk<'reader, R> {
    ebml: EbmlReader<'reader, R>,
    /// The number of the track whose blocks are wanted.
    track: u64,
    default_duration: Option<i64>,
    packets: Vec<Packet>,
}

/// What a `BlockGroup` says about its block.
#[derive(Clone, Copy)]
struct Group {
    is_keyframe: bool,
    duration: Option<i64>,
}

impl<'reader, R: Read + Seek> PacketWalk<'reader, R> {
    pub(crate) fn new(
        ebml: EbmlReader<'reader, R>,
        track: u64,
        default_duration: Option<i64>,
    ) -> Self {
        Self {
            ebml,
            track,
            default_duration,
            packets: Vec::new(),
        }
    }

    /// Reads every cluster from `position` on.
    pub(crate) fn run(
        mut self,
        mut position: u64,
        segment_end: u64,
    ) -> Result<Vec<Packet>, DemuxError> {
        while let Some(header) = self.ebml.header_at(position, segment_end)? {
            position = if header.id == ids::CLUSTER {
                self.cluster(&header, segment_end)?
            } else {
                let Some(size) = header.size else { break };
                header.data_start.saturating_add(size)
            };
        }
        Ok(self.packets)
    }

    /// Reads one cluster and returns where it ends.
    fn cluster(&mut self, cluster: &ElementHeader, segment_end: u64) -> Result<u64, DemuxError> {
        let end = cluster.end(segment_end);
        let mut time = 0;
        let mut position = cluster.data_start;
        while let Some(child) = self.ebml.header_at(position, end)? {
            // A cluster of unknown size ends at the next top-level element.
            if cluster.size.is_none() && ids::LEVEL_ONE.contains(&child.id) {
                return Ok(position);
            }
            let Some(size) = child.size else {
                return Err(DemuxError::invalid(
                    MATROSKA,
                    "unknown-size element in a cluster",
                ));
            };
            // Also keeps the work in line with the size of the file: otherwise
            // every group could claim all that follows.
            let child_end = child.data_start.saturating_add(size);
            if child_end > end {
                return Err(DemuxError::invalid(
                    MATROSKA,
                    "an element longer than its cluster",
                ));
            }
            match child.id {
                ids::CLUSTER_TIMESTAMP => {
                    let data = self.ebml.data(&child, 8)?;
                    time = i64::try_from(element::unsigned(&data))
                        .map_err(|_| DemuxError::invalid(MATROSKA, "a senseless time"))?;
                }
                ids::SIMPLE_BLOCK => self.block(&child, size, time, None)?,
                ids::BLOCK_GROUP => self.group(&child, time)?,
                _ => {}
            }
            position = child_end;
        }
        Ok(if cluster.size.is_none() {
            position
        } else {
            end
        })
    }

    fn group(&mut self, group: &ElementHeader, time: i64) -> Result<(), DemuxError> {
        let mut block = None;
        let mut details = Group {
            is_keyframe: true,
            duration: None,
        };
        for child in self.ebml.children(group)? {
            match child.id {
                ids::BLOCK => block = Some(child),
                ids::REFERENCE_BLOCK => details.is_keyframe = false,
                ids::BLOCK_DURATION => {
                    let duration = element::unsigned(&self.ebml.data(&child, 8)?);
                    details.duration = i64::try_from(duration).ok().filter(|time| *time > 0);
                }
                _ => {}
            }
        }
        match block {
            Some(block) => self.block(&block, block.size.unwrap_or(0), time, Some(details)),
            None => Ok(()),
        }
    }

    fn block(
        &mut self,
        block: &ElementHeader,
        size: u64,
        cluster_time: i64,
        group: Option<Group>,
    ) -> Result<(), DemuxError> {
        let invalid = || DemuxError::invalid(MATROSKA, "invalid block");
        let length = size.min(block_header::MAX_LENGTH);
        let start = self.ebml.read_at(block.data_start, length)?;
        let header = BlockHeader::parse(&start).ok_or_else(invalid)?;
        if header.track != self.track {
            return Ok(());
        }
        if header.laced {
            return Err(DemuxError::not_supported(
                "video with several frames in a block",
            ));
        }
        let offset = block.data_start + header.length;
        let size = size.checked_sub(header.length).ok_or_else(invalid)?;
        let size = u32::try_from(size)
            .ok()
            .filter(|size| *size <= MAX_PACKET)
            .ok_or_else(invalid)?;
        if offset + u64::from(size) > self.ebml.file_size() {
            return Err(DemuxError::invalid(
                MATROSKA,
                "the file ends inside a block",
            ));
        }
        let time = cluster_time.saturating_add(i64::from(header.relative));
        if time < 0 {
            return Err(DemuxError::not_supported("a frame before the start"));
        }
        if self.packets.len() >= MAX_PACKETS {
            return Err(DemuxError::not_supported("a video this long"));
        }
        self.packets.push(Packet {
            offset,
            size,
            time,
            duration: group
                .and_then(|group| group.duration)
                .or(self.default_duration),
            is_keyframe: group.map_or(header.keyframe, |group| group.is_keyframe),
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::time::Duration;
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_group_cannot_reach_past_its_cluster() {
        // Clusters of one group each, which claims the rest of the file.
        let mut bytes = Vec::new();
        for _ in 0..70_000 {
            bytes.extend([0x1F, 0x43, 0xB6, 0x75, 0x89]);
            bytes.extend([0xA0, 0x01, 0, 0, 0x10, 0, 0, 0, 0]);
        }
        let size = bytes.len() as u64;
        let mut cursor = Cursor::new(bytes);
        let started = Instant::now();
        let walk = PacketWalk::new(EbmlReader::new(&mut cursor, size), 1, None);
        assert!(walk.run(0, size).is_err());
        assert!(started.elapsed() < Duration::from_secs(5), "it gives up");
    }

    #[test]
    fn frames_before_the_start_are_refused() {
        // A cluster without a time, with a block one unit before it.
        let mut bytes = vec![0x1F, 0x43, 0xB6, 0x75, 0x87];
        bytes.extend([0xA3, 0x85, 0x81, 0xFF, 0xFF, 0x80, 0]);
        let size = bytes.len() as u64;
        let mut cursor = Cursor::new(bytes);
        let walk = PacketWalk::new(EbmlReader::new(&mut cursor, size), 1, None);
        assert!(matches!(
            walk.run(0, size),
            Err(DemuxError::NotSupported(_))
        ));
    }
}

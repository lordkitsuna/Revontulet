//! `VideoFile`: an open file with its video track.

use std::fs::File;
use std::io::BufReader;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;

use crate::demux_error::DemuxError;
use crate::matroska::MatroskaFile;
use crate::mp4::Mp4File;
use crate::video_track::Packet;
use crate::video_track::VideoTrack;

/// The first bytes of a Matroska or WebM file.
const EBML_MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
/// The largest packet read: far more than any frame, so that a damaged size
/// cannot take all memory.
pub(crate) const MAX_PACKET: u32 = 256 * 1024 * 1024;
/// More packets than a track has in 24 hours at 120 frames a second. Damaged
/// tables can claim billions in a few bytes.
pub(crate) const MAX_PACKETS: usize = 24 * 60 * 60 * 120;

/// An open Matroska, WebM or MP4 file with its first video track.
#[derive(Debug)]
pub struct VideoFile<R> {
    reader: R,
    size: u64,
    container: Container,
}

#[derive(Debug)]
enum Container {
    Matroska(MatroskaFile),
    Mp4(Mp4File),
}

impl VideoFile<BufReader<File>> {
    /// Opens a file and reads its header.
    ///
    /// # Errors
    /// If the file cannot be read, is damaged, or is one this crate does not
    /// read.
    pub fn open(file: &Path) -> Result<Self, DemuxError> {
        Self::read(BufReader::new(File::open(file)?))
    }
}

impl<R: Read + Seek> VideoFile<R> {
    /// Reads the header of the file in `reader`.
    ///
    /// # Errors
    /// The same as for [`VideoFile::open`].
    pub fn read(mut reader: R) -> Result<Self, DemuxError> {
        let size = reader.seek(SeekFrom::End(0))?;
        reader.seek(SeekFrom::Start(0))?;
        let mut start = Vec::new();
        reader.by_ref().take(8).read_to_end(&mut start)?;
        reader.seek(SeekFrom::Start(0))?;
        let container = if start.starts_with(&EBML_MAGIC) {
            Container::Matroska(MatroskaFile::read(&mut reader, size)?)
        } else if matches!(
            start.get(4..8),
            Some(b"ftyp" | b"moov" | b"mdat" | b"free" | b"skip" | b"wide")
        ) {
            Container::Mp4(Mp4File::read(&mut reader, size)?)
        } else {
            return Err(DemuxError::not_supported("this container"));
        };
        Ok(Self {
            reader,
            size,
            container,
        })
    }

    /// What the header says about the video.
    #[must_use]
    pub fn track(&self) -> &VideoTrack {
        match &self.container {
            Container::Matroska(file) => &file.track,
            Container::Mp4(file) => &file.track,
        }
    }

    /// Lists the video's packets in the order they are decoded. In a Matroska
    /// file this visits every block, so keep the list.
    ///
    /// # Errors
    /// The same as for [`VideoFile::open`], and if there are no packets.
    pub fn list_packets(&mut self) -> Result<Vec<Packet>, DemuxError> {
        let packets = match &self.container {
            Container::Matroska(file) => file.list_packets(&mut self.reader, self.size)?,
            Container::Mp4(file) => file.packets.clone(),
        };
        if packets.is_empty() {
            return Err(DemuxError::not_supported("a video track without packets"));
        }
        Ok(packets)
    }

    /// Reads the data of one of the video's packets into `data`, replacing
    /// what it held.
    ///
    /// # Errors
    /// If reading fails.
    pub fn read_packet(&mut self, packet: &Packet, data: &mut Vec<u8>) -> Result<(), DemuxError> {
        self.read_packet_start(packet, packet.size, data)
    }

    /// Reads no more than the first `most` bytes of a packet, plus those the
    /// file leaves out.
    ///
    /// # Errors
    /// If reading fails.
    pub fn read_packet_start(
        &mut self,
        packet: &Packet,
        most: u32,
        data: &mut Vec<u8>,
    ) -> Result<(), DemuxError> {
        data.clear();
        data.extend_from_slice(&self.track().prefix);
        self.reader.seek(SeekFrom::Start(packet.offset))?;
        let size = u64::from(packet.size.min(most));
        let read = self.reader.by_ref().take(size).read_to_end(data)?;
        if read as u64 != size {
            return Err(DemuxError::Io(std::io::ErrorKind::UnexpectedEof.into()));
        }
        Ok(())
    }
}

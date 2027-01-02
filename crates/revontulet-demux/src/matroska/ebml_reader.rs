//! `EbmlReader`: element headers read from a seekable file, so large
//! elements (clusters, attachment data) are skipped, not read.

use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::time::Instant;

use crate::demux_error::DemuxError;
use crate::matroska::element;
use crate::matroska::skips::Skips;
use crate::matroska::skips::Way;

/// The container name in errors.
pub const MATROSKA: &str = "Matroska";

/// The most children [`EbmlReader::children`] lists. Its callers list
/// block groups (a handful of children), attached files (a handful) and
/// the attachments (one per font, hundreds at most); an empty child costs
/// a file two bytes, so a crafted group would otherwise list millions.
pub const MAX_CHILDREN: usize = 16_384;

/// How much is read at once of what is not needed.
const READ_ON: usize = 1 << 20;

/// An element's place in the file. `size` is `None` for unknown-size
/// elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ElementHeader {
    pub id: u32,
    pub position: u64,
    pub data_start: u64,
    pub size: Option<u64>,
}

impl ElementHeader {
    /// Where the element's data ends: its size, or `limit` when unknown or
    /// past it.
    #[must_use]
    pub fn end(&self, limit: u64) -> u64 {
        self.size.map_or(limit, |size| {
            self.data_start.saturating_add(size).min(limit)
        })
    }
}

/// Reads element headers and data from `reader` (of `file_size` bytes).
pub struct EbmlReader<'reader, R> {
    reader: &'reader mut R,
    file_size: u64,
    /// Where `reader` stands after this reader's last read, so the next
    /// read needs no `stream_position` (on a `BufReader<File>` it asks
    /// the file: a system call per element header). `None` until the
    /// first read, and after a failed one.
    position: Option<u64>,
    skips: Skips,
    /// Takes what is read and not needed. Empty until then.
    unneeded: Vec<u8>,
}

impl<'reader, R: Read + Seek> EbmlReader<'reader, R> {
    pub fn new(reader: &'reader mut R, file_size: u64) -> Self {
        Self {
            reader,
            file_size,
            position: None,
            skips: Skips::default(),
            unneeded: Vec::new(),
        }
    }

    #[must_use]
    pub fn file_size(&self) -> u64 {
        self.file_size
    }

    /// The element header at `position`, or `None` when there is no room
    /// for one before `limit`.
    ///
    /// # Errors
    /// Reading fails, or the id or size is invalid.
    pub fn header_at(
        &mut self,
        position: u64,
        limit: u64,
    ) -> Result<Option<ElementHeader>, DemuxError> {
        let available = limit.min(self.file_size).saturating_sub(position).min(12);
        if available < 2 {
            return Ok(None);
        }
        let bytes = self.read_at(position, available)?;
        let (id, id_length) = element::element_id(&bytes)
            .ok_or_else(|| DemuxError::invalid(MATROSKA, "bad element id"))?;
        let (size, size_length) = element::element_size(&bytes[id_length..])
            .ok_or_else(|| DemuxError::invalid(MATROSKA, "bad element size"))?;
        Ok(Some(ElementHeader {
            id,
            position,
            data_start: position + (id_length + size_length) as u64,
            size,
        }))
    }

    /// The element's data, refused above `max` bytes.
    ///
    /// # Errors
    /// Reading fails, or the element is unknown-size or too large.
    pub fn data(&mut self, header: &ElementHeader, max: u64) -> Result<Vec<u8>, DemuxError> {
        let Some(size) = header.size else {
            return Err(DemuxError::invalid(MATROSKA, "unknown-size element"));
        };
        if size > max {
            return Err(DemuxError::invalid(
                MATROSKA,
                format!("element {:#x} too large", header.id),
            ));
        }
        let length = size.min(self.file_size.saturating_sub(header.data_start));
        self.read_at(header.data_start, length)
    }

    /// Up to `length` bytes at `position` (fewer at the end of the file).
    ///
    /// # Errors
    /// Reading fails.
    pub fn read_at(&mut self, position: u64, length: u64) -> Result<Vec<u8>, DemuxError> {
        let length = length.min(self.file_size.saturating_sub(position));
        let mut buffer = vec![0_u8; usize::try_from(length).unwrap_or(0)];
        // A relative seek keeps a BufReader's buffer when `position` lies
        // in it; an absolute one always empties it, so walking a cluster's
        // blocks made one small read per block.
        let current = match self.position.take() {
            Some(current) => current,
            None => self.reader.stream_position()?,
        };
        let skipped = position.checked_sub(current);
        let skipped = skipped.filter(|_| position <= self.file_size);
        let way = skipped.and_then(|skipped| Some((skipped, self.skips.way(skipped)?)));
        let started = Instant::now();
        match (
            way,
            i64::try_from(i128::from(position) - i128::from(current)),
        ) {
            (Some((skipped, Way::ReadOn)), _) => self.read_on(skipped)?,
            (_, Ok(offset)) => self.reader.seek_relative(offset)?,
            (_, Err(_)) => {
                self.reader.seek(SeekFrom::Start(position))?;
            }
        }
        self.reader.read_exact(&mut buffer)?;
        if let Some((skipped, _)) = way {
            self.skips.took(skipped, started.elapsed());
        }
        self.position = Some(position + length);
        Ok(buffer)
    }

    /// Reads this many bytes and forgets them.
    fn read_on(&mut self, mut count: u64) -> Result<(), DemuxError> {
        self.unneeded.resize(READ_ON, 0);
        while count > 0 {
            let part = usize::try_from(count).map_or(READ_ON, |count| count.min(READ_ON));
            self.reader.read_exact(&mut self.unneeded[..part])?;
            count -= part as u64;
        }
        Ok(())
    }

    /// The headers of the children of `parent`, without their data: the
    /// first [`MAX_CHILDREN`]. A child of unknown size is the last one
    /// listed.
    ///
    /// # Errors
    /// Reading fails or a header is invalid.
    pub fn children(&mut self, parent: &ElementHeader) -> Result<Vec<ElementHeader>, DemuxError> {
        let end = parent.end(self.file_size);
        let mut position = parent.data_start;
        let mut found = Vec::new();
        while found.len() < MAX_CHILDREN
            && let Some(header) = self.header_at(position, end)?
        {
            found.push(header);
            match header.size {
                Some(size) => position = header.data_start.saturating_add(size),
                None => break,
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use std::io::BufReader;
    use std::io::Cursor;
    use std::io::Read;
    use std::io::Seek;
    use std::io::SeekFrom;

    use super::EbmlReader;
    use super::Way;

    /// A file that counts the reads that reach it.
    struct CountedFile {
        inner: Cursor<Vec<u8>>,
        reads: usize,
    }

    impl Read for CountedFile {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            self.reads += 1;
            self.inner.read(buffer)
        }
    }

    impl Seek for CountedFile {
        fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
            self.inner.seek(position)
        }
    }

    #[test]
    fn reads_inside_the_buffer_do_not_reach_the_file() {
        // Void elements (id 0xEC) of 10 data bytes each, one after another.
        let mut bytes = Vec::new();
        for _ in 0..100 {
            bytes.extend_from_slice(&[0xEC, 0x8A]);
            bytes.extend_from_slice(&[0; 10]);
        }
        let size = bytes.len() as u64;
        let mut reader = BufReader::with_capacity(
            4096,
            CountedFile {
                inner: Cursor::new(bytes),
                reads: 0,
            },
        );
        let mut ebml = EbmlReader::new(&mut reader, size);
        let mut position = 0;
        let mut count = 0;
        while let Some(header) = ebml.header_at(position, size).expect("header") {
            assert_eq!(header.id, 0xEC);
            position = header.end(size);
            count += 1;
        }
        assert_eq!(count, 100);
        assert_eq!(reader.get_ref().reads, 1, "one read fills the buffer");
    }

    #[test]
    fn both_ways_past_the_data_find_the_same() {
        // 1000 elements of 100,000 bytes, which is enough to try both ways.
        let mut element = vec![0xEC, 0x10, 0x01, 0x86, 0xA0];
        element.resize(5 + 100_000, 7);
        let bytes = element.repeat(1000);
        let size = bytes.len() as u64;
        let mut reader = BufReader::new(CountedFile {
            inner: Cursor::new(bytes),
            reads: 0,
        });
        let mut ebml = EbmlReader::new(&mut reader, size);
        let mut position = 0;
        let mut ways = Vec::new();
        for number in 0..1000 {
            ways.extend(ebml.skips.way(100_000));
            let header = ebml.header_at(position, size).expect("it can be read");
            let header = header.expect("there are 1000");
            let found = (header.id, header.position, header.size);
            assert_eq!(found, (0xEC, 100_005 * number, Some(100_000)), "{number}");
            position = header.end(size);
        }
        assert_eq!(position, size, "the end");
        assert!(ways.contains(&Way::Jump), "jumps");
        assert!(ways.contains(&Way::ReadOn), "reading on");
    }

    #[test]
    fn children_are_listed_to_the_limit() {
        // A BlockGroup (0xA0) of a million empty Void children.
        let count = 1_000_000_usize;
        let mut bytes = vec![0xA0, 0x01];
        bytes.extend_from_slice(&((count * 2) as u64).to_be_bytes()[1..]);
        for _ in 0..count {
            bytes.extend_from_slice(&[0xEC, 0x80]);
        }
        let size = bytes.len() as u64;
        let mut cursor = Cursor::new(bytes);
        let mut ebml = EbmlReader::new(&mut cursor, size);
        let group = ebml.header_at(0, size).expect("header").expect("a group");
        assert_eq!(
            ebml.children(&group).expect("children").len(),
            super::MAX_CHILDREN
        );
    }
}

//! `SampleTable`: where a track's samples are and when they are shown, from
//! its `stbl` box.

use crate::byte_cursor::ByteCursor;
use crate::byte_cursor::Truncated;
use crate::demux_error::DemuxError;
use crate::mp4::boxes;
use crate::mp4::boxes::MP4;
use crate::video_file::MAX_PACKET;
use crate::video_file::MAX_PACKETS;
use crate::video_track::Packet;

/// FFmpeg reads larger steps between decoding times as corrections backwards.
const MAX_STEP: u32 = u32::MAX - 480_000;

/// The tables of an `stbl` box.
#[derive(Debug, Default)]
pub struct SampleTable {
    /// `stts`: how many samples share a step between decoding times, and it.
    steps: Vec<(u32, u32)>,
    /// `ctts`: how many samples share a delay from decoding to showing.
    delays: Vec<(u32, i64)>,
    /// `stsc`: the first chunk of a run (from 1), and the samples per chunk.
    chunk_runs: Vec<(u32, u32)>,
    chunk_offsets: Vec<u64>,
    sizes: Sizes,
    /// `stss`: the numbers (from 1) of the keyframes. `None`: all are.
    keyframes: Option<Vec<u32>>,
}

/// `stsz`.
#[derive(Debug)]
enum Sizes {
    Each(Vec<u32>),
    Same { size: u32, count: u32 },
}

impl Default for Sizes {
    fn default() -> Self {
        Self::Each(Vec::new())
    }
}

impl SampleTable {
    /// # Errors
    /// If a table is cut short.
    pub fn parse(stbl: &[u8]) -> Result<Self, DemuxError> {
        let mut table = Self::default();
        if let Some(stts) = boxes::child(stbl, b"stts")? {
            table.steps = entries(stts, "stts", |cursor| Ok((cursor.u32()?, cursor.u32()?)))?;
            if table.steps.iter().any(|(_, step)| *step > MAX_STEP) {
                return Err(DemuxError::not_supported("decoding times that go back"));
            }
        }
        if let Some(ctts) = boxes::child(stbl, b"ctts")? {
            // Version 0 says unsigned, but files with negative delays use it.
            table.delays = entries(ctts, "ctts", |cursor| {
                Ok((cursor.u32()?, i64::from(cursor.i32()?)))
            })?;
        }
        if let Some(stsc) = boxes::child(stbl, b"stsc")? {
            table.chunk_runs = entries(stsc, "stsc", |cursor| {
                let run = (cursor.u32()?, cursor.u32()?);
                cursor.skip(4)?;
                Ok(run)
            })?;
        }
        if let Some(stco) = boxes::child(stbl, b"stco")? {
            table.chunk_offsets = entries(stco, "stco", |cursor| Ok(cursor.u32()?.into()))?;
        } else if let Some(co64) = boxes::child(stbl, b"co64")? {
            table.chunk_offsets = entries(co64, "co64", |cursor| cursor.u64())?;
        }
        if let Some(stss) = boxes::child(stbl, b"stss")? {
            let keyframes = entries(stss, "stss", |cursor| cursor.u32())?;
            if keyframes.contains(&0) {
                return Err(DemuxError::not_supported("samples counted from 0"));
            }
            table.keyframes = Some(keyframes);
        }
        if let Some(stsz) = boxes::child(stbl, b"stsz")? {
            table.sizes = read_sizes(stsz)?;
        } else if boxes::child(stbl, b"stz2")?.is_some() {
            return Err(DemuxError::not_supported("a compact size table"));
        }
        Ok(table)
    }

    /// The samples in decoding order.
    ///
    /// # Errors
    /// If the tables contradict each other or the file.
    pub fn packets(&self, file_size: u64) -> Result<Vec<Packet>, DemuxError> {
        let (count, bytes) = match &self.sizes {
            Sizes::Each(sizes) => (
                sizes.len(),
                sizes.iter().map(|size| u64::from(*size)).sum::<u64>(),
            ),
            Sizes::Same { count, size } => (to_count(*count), u64::from(*count) * u64::from(*size)),
        };
        // Samples do not overlap. This also keeps a few bytes from claiming
        // millions of samples.
        if bytes > file_size {
            return Err(DemuxError::invalid(MP4, "samples larger than the file"));
        }
        if count > MAX_PACKETS {
            return Err(DemuxError::not_supported("a video this long"));
        }
        let mut steps = self
            .steps
            .iter()
            .flat_map(|(count, step)| std::iter::repeat_n(i64::from(*step), to_count(*count)));
        let mut delays = self
            .delays
            .iter()
            .flat_map(|(count, delay)| std::iter::repeat_n(*delay, to_count(*count)));
        let mut keyframes = self.keyframes.iter().flatten().copied().peekable();
        let mut packets = Vec::new();
        let mut decoding_time: i64 = 0;
        let mut run = 0;
        for (chunk, offset) in (1_u32..).zip(&self.chunk_offsets) {
            while self
                .chunk_runs
                .get(run + 1)
                .is_some_and(|(first, _)| *first <= chunk)
            {
                run += 1;
            }
            let samples = self.chunk_runs.get(run).map_or(0, |(_, samples)| *samples);
            let mut offset = *offset;
            for _ in 0..samples {
                if packets.len() == count {
                    break;
                }
                let size = match &self.sizes {
                    Sizes::Each(sizes) => sizes[packets.len()],
                    Sizes::Same { size, .. } => *size,
                };
                let end = offset.saturating_add(size.into());
                if size > MAX_PACKET || end > file_size {
                    return Err(DemuxError::invalid(
                        MP4,
                        "a sample past the end of the file",
                    ));
                }
                let step = steps
                    .next()
                    .ok_or_else(|| DemuxError::invalid(MP4, "samples without a time"))?;
                let number = u32::try_from(packets.len() + 1).unwrap_or(u32::MAX);
                while keyframes.next_if(|keyframe| *keyframe < number).is_some() {}
                packets.push(Packet {
                    offset,
                    size,
                    time: decoding_time.saturating_add(delays.next().unwrap_or(0)),
                    duration: Some(step).filter(|step| *step > 0),
                    is_keyframe: self.keyframes.is_none() || keyframes.peek() == Some(&number),
                });
                offset = end;
                decoding_time = decoding_time.saturating_add(step);
            }
        }
        if packets.len() != count {
            return Err(DemuxError::invalid(MP4, "samples without a place"));
        }
        Ok(packets)
    }
}

/// Counts too large for memory are refused later anyway.
fn to_count(count: u32) -> usize {
    usize::try_from(count).unwrap_or(usize::MAX)
}

fn read_sizes(stsz: &[u8]) -> Result<Sizes, DemuxError> {
    let error = boxes::truncated("stsz");
    let mut cursor = ByteCursor::new(stsz);
    cursor.skip(4).map_err(&error)?;
    let size = cursor.u32().map_err(&error)?;
    let count = cursor.u32().map_err(&error)?;
    if size != 0 {
        return Ok(Sizes::Same { size, count });
    }
    let mut sizes = Vec::new();
    for _ in 0..count {
        sizes.push(cursor.u32().map_err(&error)?);
    }
    Ok(Sizes::Each(sizes))
}

/// Reads a table: version and flags, a count, then the entries. Memory grows
/// with the entries there are, not with the count the file claims.
fn entries<T>(
    payload: &[u8],
    name: &'static str,
    read: impl Fn(&mut ByteCursor<'_>) -> Result<T, Truncated>,
) -> Result<Vec<T>, DemuxError> {
    let error = boxes::truncated(name);
    let mut cursor = ByteCursor::new(payload);
    cursor.skip(4).map_err(&error)?;
    let count = cursor.u32().map_err(&error)?;
    let mut entries = Vec::new();
    for _ in 0..count {
        entries.push(read(&mut cursor).map_err(&error)?);
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three samples in two chunks, shown in the order 0, 2, 1.
    fn table() -> SampleTable {
        SampleTable {
            steps: vec![(3, 10)],
            delays: vec![(1, 10), (1, 20), (1, 0)],
            chunk_runs: vec![(1, 2), (2, 1)],
            chunk_offsets: vec![100, 500],
            sizes: Sizes::Each(vec![5, 6, 7]),
            keyframes: Some(vec![1]),
        }
    }

    #[test]
    fn samples_have_places_and_times() {
        let packets = table().packets(1000).expect("a sound table");
        let places: Vec<_> = packets.iter().map(|p| (p.offset, p.size)).collect();
        assert_eq!(places, [(100, 5), (105, 6), (500, 7)]);
        let times: Vec<_> = packets.iter().map(|p| p.time).collect();
        assert_eq!(times, [10, 30, 20]);
        let keyframes: Vec<_> = packets.iter().map(|p| p.is_keyframe).collect();
        assert_eq!(keyframes, [true, false, false]);
    }

    #[test]
    fn contradicting_tables_are_errors() {
        assert!(table().packets(506).is_err(), "past the end of the file");
        let mut few_places = table();
        few_places.chunk_offsets.pop();
        assert!(few_places.packets(1000).is_err(), "too few chunks");
        let mut few_times = table();
        few_times.steps = vec![(2, 10)];
        assert!(few_times.packets(1000).is_err(), "too few times");
        let mut huge = table();
        huge.sizes = Sizes::Same {
            size: 1,
            count: u32::MAX,
        };
        assert!(huge.packets(1000).is_err(), "billions of samples");
        assert!(huge.packets(u64::MAX).is_err(), "too long a video");
    }

    #[test]
    fn steps_back_and_samples_counted_from_0_are_refused() {
        let table = |kind: &[u8; 4], entry: &[u32]| {
            let mut bytes = (16 + 4 * u32::try_from(entry.len()).expect("few"))
                .to_be_bytes()
                .to_vec();
            bytes.extend(kind);
            bytes.extend([0, 0, 0, 0, 0, 0, 0, 1]);
            bytes.extend(entry.iter().flat_map(|value| value.to_be_bytes()));
            bytes
        };
        let back = SampleTable::parse(&table(b"stts", &[1, u32::MAX - 499]));
        assert!(matches!(back, Err(DemuxError::NotSupported(_))));
        let from_0 = SampleTable::parse(&table(b"stss", &[0]));
        assert!(matches!(from_0, Err(DemuxError::NotSupported(_))));
        assert!(SampleTable::parse(&table(b"stss", &[1])).is_ok());
    }
}

//! `EditList`: when a track starts, and which part of it is shown.

use crate::byte_cursor::ByteCursor;
use crate::demux_error::DemuxError;
use crate::mp4::boxes;
use crate::mp4::boxes::MP4;
use crate::video_track::Packet;

/// An `elst` box that shows one piece of the track, maybe after a delay. All
/// in the track's units.
#[derive(Debug, PartialEq)]
pub struct EditList {
    delay: i64,
    /// Where the piece starts in the track.
    start: i64,
    duration: i64,
}

impl EditList {
    /// `scale` and `movie_scale` are units per second of the track and of the
    /// whole file.
    ///
    /// # Errors
    /// If the box is damaged, or does more than show one piece.
    pub fn parse(elst: &[u8], scale: u32, movie_scale: u32) -> Result<Self, DemuxError> {
        let error = boxes::truncated("elst");
        let mut cursor = ByteCursor::new(elst);
        let version = cursor.u8().map_err(&error)?;
        cursor.skip(3).map_err(&error)?;
        let count = cursor.u32().map_err(&error)?;
        let mut delay: i64 = 0;
        let mut piece = None;
        for _ in 0..count {
            let (duration, start) = if version == 1 {
                (cursor.u64().map_err(&error)?, cursor.i64().map_err(&error)?)
            } else {
                let duration = cursor.u32().map_err(&error)?;
                (duration.into(), cursor.i32().map_err(&error)?.into())
            };
            let speed = cursor.u32().map_err(&error)?;
            let duration = i128::from(duration) * i128::from(scale);
            let duration = (duration + i128::from(movie_scale / 2)) / i128::from(movie_scale);
            let duration = i64::try_from(duration)
                .map_err(|_| DemuxError::invalid(MP4, "a senseless edit list"))?;
            if start == -1 && piece.is_none() {
                delay = delay.saturating_add(duration);
            } else if start >= 0 && piece.is_none() && speed == 1 << 16 && duration > 0 {
                piece = Some((start, duration));
            } else {
                return Err(DemuxError::not_supported("an edit list like this one"));
            }
        }
        let (start, duration) =
            piece.ok_or_else(|| DemuxError::not_supported("an edit list that shows nothing"))?;
        Ok(Self {
            delay,
            start,
            duration,
        })
    }

    /// Moves the times as FFmpeg does: the first frame is shown right after
    /// the delay, even if the piece starts a little before it.
    ///
    /// # Errors
    /// If the piece leaves frames out.
    pub fn apply(&self, packets: &mut [Packet]) -> Result<(), DemuxError> {
        let end = self.start.saturating_add(self.duration);
        if packets
            .iter()
            .any(|packet| packet.time < self.start || packet.time >= end)
        {
            return Err(DemuxError::not_supported("an edit list that hides frames"));
        }
        let first = packets.iter().map(|packet| packet.time).min();
        let first = first.unwrap_or_default();
        for packet in packets {
            packet.time = packet.time.saturating_sub(first).saturating_add(self.delay);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An `elst` box of version 0.
    fn edit_list(edits: &[(u32, i32)]) -> Vec<u8> {
        let mut bytes = vec![0; 4];
        bytes.extend(u32::try_from(edits.len()).expect("few").to_be_bytes());
        for (duration, start) in edits {
            bytes.extend(duration.to_be_bytes());
            bytes.extend(start.to_be_bytes());
            bytes.extend([0, 1, 0, 0]);
        }
        bytes
    }

    fn packets(times: &[i64]) -> Vec<Packet> {
        let at = |&time| Packet {
            offset: 0,
            size: 1,
            time,
            duration: None,
            is_keyframe: true,
        };
        times.iter().map(at).collect()
    }

    /// The times after the edits, at 25000 units a second.
    fn moved(edits: &[(u32, i32)], times: &[i64]) -> Result<Vec<i64>, DemuxError> {
        let mut packets = packets(times);
        EditList::parse(&edit_list(edits), 25_000, 1000)?.apply(&mut packets)?;
        Ok(packets.iter().map(|packet| packet.time).collect())
    }

    // The numbers in the next two tests are what ffprobe 8.1 gives.

    #[test]
    fn the_first_frame_starts_right_after_the_delay() {
        let times = [2000, 5000, 3000, 4000];
        let found = moved(&[(480, 0)], &times).expect("supported");
        assert_eq!(found, [0, 3000, 1000, 2000]);
        let found = moved(&[(500, -1), (480, 2000)], &times).expect("supported");
        assert_eq!(found, [12_500, 15_500, 13_500, 14_500]);
    }

    #[test]
    fn hidden_frames_are_refused() {
        let times = [0, 1000, 2000, 3000];
        for edits in [
            // Hidden at the start, although the delay moves them past 0.
            vec![(500, -1), (5000, 3000)],
            // Hidden at the end.
            vec![(120, 0)],
        ] {
            let refused = moved(&edits, &times);
            assert!(matches!(refused, Err(DemuxError::NotSupported(_))));
        }
    }

    #[test]
    fn other_edit_lists_are_refused() {
        for edits in [vec![(500, 0), (500, 90_000)], vec![(500, -1)], vec![(0, 0)]] {
            let refused = moved(&edits, &[0]);
            assert!(matches!(refused, Err(DemuxError::NotSupported(_))));
        }
    }
}

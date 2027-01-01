//! Which frames a file has, and where decoding can start.

use revontulet_api::Rational;

use crate::stream_description::COMMON_RATES;

/// Which frames a file has, and where decoding can start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FrameIndex {
    pub(crate) frames: Frames,
    /// Numbers of the frames at which decoding can start, rising.
    pub(crate) keyframes: Vec<usize>,
    /// How long the last frame is shown, in units of the time base.
    pub(crate) last_duration: Option<i64>,
}

/// How frames are told apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Frames {
    /// By their times, strictly rising, in units of the time base.
    Timed(Vec<i64>),
    /// Only by counting from the start, because some have no time.
    Counted(usize),
}

/// One packet of the video track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Packet {
    pub(crate) time: Option<i64>,
    pub(crate) duration: Option<i64>,
    pub(crate) is_keyframe: bool,
    /// The file says that the frame must not be shown.
    pub(crate) is_discarded: bool,
}

/// Where to start decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    Beginning,
    /// At the keyframe that is this frame.
    Keyframe(usize),
}

impl FrameIndex {
    /// Builds the index from the packets in file order. `None` if they do not
    /// tell which frames come out of the decoder.
    pub(crate) fn from_packets(packets: &[Packet]) -> Option<Self> {
        let first = packets.first().filter(|first| first.is_keyframe)?;
        let mut times = Vec::with_capacity(packets.len());
        for packet in packets {
            // Frames before the first keyframe cannot be decoded, and
            // decoders differ in what they do with them.
            if packet.is_discarded || packet.time? < first.time? {
                return None;
            }
            times.push(packet.time?);
        }
        times.sort_unstable();
        Self::from_times(times, packets)
    }

    /// Builds the index from the times of the decoded frames, in order.
    pub(crate) fn from_decoded(decoded: &[Option<i64>], packets: &[Packet]) -> Self {
        let times: Option<Vec<i64>> = decoded.iter().copied().collect();
        times
            .and_then(|times| Self::from_times(times, packets))
            .unwrap_or(Self {
                frames: Frames::Counted(decoded.len()),
                keyframes: Vec::new(),
                last_duration: None,
            })
    }

    /// `None` if the times do not rise.
    fn from_times(times: Vec<i64>, packets: &[Packet]) -> Option<Self> {
        if !times.is_sorted_by(|left, right| left < right) {
            return None;
        }
        let mut keyframes = Vec::new();
        for packet in packets.iter().filter(|packet| packet.is_keyframe) {
            if let Ok(frame) = times.binary_search(&packet.time?) {
                keyframes.push(frame);
            }
        }
        keyframes.sort_unstable();
        let last = times.last().copied();
        Some(Self {
            last_duration: packets
                .iter()
                .find(|packet| packet.time == last)
                .and_then(|packet| packet.duration)
                .filter(|&duration| duration > 0),
            frames: Frames::Timed(times),
            keyframes,
        })
    }

    pub(crate) fn frame_count(&self) -> usize {
        match &self.frames {
            Frames::Timed(times) => times.len(),
            Frames::Counted(count) => *count,
        }
    }

    /// The time of a frame, if it has one.
    pub(crate) fn time(&self, frame: usize) -> Option<i64> {
        match &self.frames {
            Frames::Timed(times) => times.get(frame).copied(),
            Frames::Counted(_) => None,
        }
    }

    /// How long a frame is shown.
    pub(crate) fn duration(&self, frame: usize) -> Option<i64> {
        let time = self.time(frame)?;
        match self.time(frame + 1) {
            Some(next) => next.checked_sub(time),
            None => self.last_duration,
        }
    }

    /// Where to start decoding to get `frame` right.
    ///
    /// This is one keyframe earlier than needed, as a precaution: a file may
    /// mark a frame as a keyframe although later frames look further back.
    pub(crate) fn start_for(&self, frame: usize) -> Start {
        let usable = self
            .keyframes
            .partition_point(|&keyframe| keyframe <= frame);
        match usable.checked_sub(2).map(|place| self.keyframes[place]) {
            None | Some(0) => Start::Beginning,
            Some(keyframe) => Start::Keyframe(keyframe),
        }
    }

    /// The first of `rates` that every frame's time agrees with, allowing for
    /// times rounded to the time base. Failing that, the first common one that they
    /// agree with except for rounding to milliseconds, or for what rounding adds up to in
    /// a file joined from several.
    pub(crate) fn frame_rate(&self, time_base: Rational, rates: &[Rational]) -> Option<Rational> {
        match &self.frames {
            Frames::Timed(times) => {
                let fits = |rate: Rational, rounding| is_constant(times, time_base, rate, rounding);
                let mut exact = rates.iter().copied();
                let common = rates
                    .iter()
                    .copied()
                    .filter(|rate| COMMON_RATES.contains(rate));
                exact
                    .find(|&rate| fits(rate, Rounding::Once))
                    .or_else(|| {
                        let mut common = common.clone();
                        common.find(|&rate| fits(rate, Rounding::ToMilliseconds))
                    })
                    .or_else(|| common.clone().find(|&rate| fits(rate, Rounding::AddsUp)))
            }
            // Formats without times have a constant rate by design.
            Frames::Counted(_) => rates.first().copied(),
        }
    }
}

/// How far times may be from a constant rate.
#[derive(Clone, Copy)]
enum Rounding {
    /// Each time was rounded by itself.
    Once,
    /// The same, but to milliseconds, as in a file made of a Matroska one without encoding
    /// it again. Its own times can be finer.
    ToMilliseconds,
    /// Each gap was. In all, they stay within half a frame, so that the sound still fits.
    AddsUp,
}

fn is_constant(times: &[i64], time_base: Rational, rate: Rational, rounding: Rounding) -> bool {
    // Compares n / rate with the time since the first frame, both multiplied
    // by rate.numerator * time_base.denominator to stay exact.
    let unit = i128::from(time_base.numerator) * i128::from(rate.numerator);
    let step = i128::from(time_base.denominator) * i128::from(rate.denominator);
    let millisecond = (i128::from(time_base.denominator) * i128::from(rate.numerator)) / 1000 + 1;
    let once = match rounding {
        Rounding::Once | Rounding::AddsUp => unit,
        Rounding::ToMilliseconds => unit.max(millisecond),
    };
    let limit = match rounding {
        Rounding::Once | Rounding::ToMilliseconds => once,
        Rounding::AddsUp => step / 2,
    };
    let first = times.first().map_or(0, |&time| i128::from(time));
    let mut expected: i128 = 0;
    let mut last_error: i128 = 0;
    for &time in times {
        let since_first = i128::from(time) - first;
        let Some(found) = since_first.checked_mul(unit) else {
            return false;
        };
        let error = found - expected;
        if error.abs() > limit || (error - last_error).abs() > 2 * once {
            return false;
        }
        last_error = error;
        expected = expected.saturating_add(step);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(time: i64, is_keyframe: bool) -> Packet {
        Packet {
            time: Some(time),
            duration: Some(40),
            is_keyframe,
            is_discarded: false,
        }
    }

    #[test]
    fn frames_are_in_order_of_time() {
        let packets = [
            packet(0, true),
            packet(120, false),
            packet(40, false),
            packet(200, true),
            // A picture that leads the keyframe above.
            packet(160, false),
        ];
        let index = FrameIndex::from_packets(&packets).expect("ordinary packets");
        assert_eq!(
            index.frames,
            Frames::Timed(vec![0, 40, 120, 160, 200]),
            "times"
        );
        assert_eq!(index.keyframes, [0, 4], "keyframes");
        assert_eq!(index.duration(1), Some(80), "until the next frame");
        assert_eq!(index.duration(4), Some(40), "the last packet's own");
    }

    #[test]
    fn misleading_packets_need_decoding() {
        let mut no_time = packet(40, false);
        no_time.time = None;
        let mut discarded = packet(40, false);
        discarded.is_discarded = true;
        for (what, packets) in [
            ("no packets", vec![]),
            ("no keyframe first", vec![packet(0, false)]),
            ("no time", vec![packet(0, true), no_time]),
            ("discarded", vec![packet(0, true), discarded]),
            (
                "the same time twice",
                vec![packet(0, true), packet(0, false)],
            ),
            (
                "before the keyframe",
                vec![packet(40, true), packet(0, false)],
            ),
        ] {
            assert_eq!(FrameIndex::from_packets(&packets), None, "{what}");
        }
    }

    #[test]
    fn decoding_starts_one_keyframe_early() {
        let packets: Vec<Packet> = (0..40).map(|n| packet(n, n % 10 == 0)).collect();
        let index = FrameIndex::from_packets(&packets).expect("ordinary packets");
        for (frame, start) in [
            (0, Start::Beginning),
            (19, Start::Beginning),
            (20, Start::Keyframe(10)),
            (39, Start::Keyframe(20)),
        ] {
            assert_eq!(index.start_for(frame), start, "frame {frame}");
        }
    }

    #[test]
    fn a_constant_rate_allows_for_rounding_only() {
        let milliseconds = Rational::new(1, 1000);
        let film = Rational::new(24_000, 1001);
        let mut packets: Vec<Packet> = [0, 42, 83, 125, 167, 209]
            .into_iter()
            .map(|time| packet(time, true))
            .collect();
        let index = FrameIndex::from_packets(&packets).expect("ordinary packets");
        let rates = [Rational::new(25, 1), film];
        assert_eq!(index.frame_rate(milliseconds, &rates), Some(film), "film");
        packets[5].time = Some(250);
        let index = FrameIndex::from_packets(&packets).expect("ordinary packets");
        assert_eq!(index.frame_rate(milliseconds, &rates), None, "a late frame");
    }

    /// As FFmpeg makes an MP4 file of a Matroska one without encoding it again.
    #[test]
    fn times_can_be_milliseconds_in_finer_steps() {
        let film = Rational::new(24_000, 1001);
        let fine = Rational::new(1, 16_000);
        let found = |late: i64| {
            let times = (0..100).map(|n| (n * 1001 + 12) / 24 * 16 + n / 99 * late);
            let packets: Vec<Packet> = times.map(|time| packet(time, true)).collect();
            let index = FrameIndex::from_packets(&packets).expect("ordinary packets");
            let odd = Rational::new(23_977, 1000);
            index.frame_rate(fine, &[odd, film])
        };
        assert_eq!(found(0), Some(film), "rounded to milliseconds");
        assert_eq!(found(40), None, "2.5 milliseconds late");
    }

    #[test]
    fn a_file_joined_from_several_keeps_its_rate() {
        let milliseconds = Rational::new(1, 1000);
        let film = Rational::new(24_000, 1001);
        // An average over the whole file is not taken for constant.
        let average = Rational::new(10_000, 418);
        // Each part of 10 frames lasts 417.08 ms, which was rounded up.
        let joined = |parts: i64, length: i64| {
            let times = (0..parts * 10).map(|n| n / 10 * length + (n % 10 * 1001 + 12) / 24);
            let packets: Vec<Packet> = times.map(|time| packet(time, true)).collect();
            let index = FrameIndex::from_packets(&packets).expect("ordinary packets");
            index.frame_rate(milliseconds, &[average, film])
        };
        assert_eq!(joined(20, 418), Some(film), "18 ms in all");
        assert_eq!(joined(30, 418), None, "more than half a frame");
        assert_eq!(joined(2, 425), None, "a gap");
    }
}

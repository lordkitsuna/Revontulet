//! `Skips`: whether to jump over data that is not needed, or to read on through it.
//!
//! Hard disks read on through a packet several times as fast as they jump over it. SSDs and
//! network drives may do better with a jump. Which one a file is on cannot be asked, so both
//! ways are tried, and the faster one is kept.

use std::time::Duration;

/// Shorter ways are often in the buffer already.
const SHORTEST: u64 = 8192;
/// No disk takes as long for a jump as for reading this much.
const LONGEST: u64 = 8 << 20;
/// How far each way is tried.
const TRIAL: u64 = 32 << 20;
/// How many times as far the faster one is used before both are tried again. Other programs may
/// have kept the disk busy.
const TERM: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Jump,
    ReadOn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Trying(Way),
    /// With how many times `TRIAL` are left.
    Using(Way, u32),
}

/// How far a way has led, and how long that took.
#[derive(Clone, Copy, Debug, Default)]
struct Pace {
    bytes: u64,
    time: Duration,
}

#[derive(Debug)]
pub(super) struct Skips {
    phase: Phase,
    /// From when they were last tried.
    jumps: Pace,
    reads: Pace,
    /// Since the last decision.
    now: Pace,
}

impl Default for Skips {
    fn default() -> Self {
        Self {
            phase: Phase::Trying(Way::Jump),
            jumps: Pace::default(),
            reads: Pace::default(),
            now: Pace::default(),
        }
    }
}

impl Pace {
    fn is_faster_than(self, other: Self) -> bool {
        // Bytes by time, without a division by 0.
        u128::from(self.bytes) * other.time.as_nanos()
            > u128::from(other.bytes) * self.time.as_nanos()
    }
}

impl Skips {
    /// How to get past this many bytes. `None` if there is no choice: then jump.
    pub(super) fn way(&self, bytes: u64) -> Option<Way> {
        let (Phase::Trying(way) | Phase::Using(way, _)) = self.phase;
        (SHORTEST..=LONGEST).contains(&bytes).then_some(way)
    }

    /// Takes into account how long the last way took, with the small read after it.
    pub(super) fn took(&mut self, bytes: u64, time: Duration) {
        self.now.bytes += bytes;
        self.now.time += time;
        if self.now.bytes < TRIAL {
            return;
        }
        let pace = std::mem::take(&mut self.now);
        self.phase = match self.phase {
            Phase::Trying(Way::Jump) => {
                self.jumps = pace;
                Phase::Trying(Way::ReadOn)
            }
            Phase::Trying(Way::ReadOn) => {
                self.reads = pace;
                let is_better = pace.is_faster_than(self.jumps);
                let way = if is_better { Way::ReadOn } else { Way::Jump };
                Phase::Using(way, TERM)
            }
            Phase::Using(way, left) => {
                let other = match way {
                    Way::Jump => self.reads,
                    Way::ReadOn => self.jumps,
                };
                // The start of a file may still be in memory, where all is fast.
                if left == 0 || other.is_faster_than(pace) {
                    Phase::Trying(Way::Jump)
                } else {
                    Phase::Using(way, left - 1)
                }
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKET: u64 = 200_000;

    /// Gets past 10 GB, and returns how long that took, in seconds. A jump and the bytes
    /// have these costs.
    fn seconds(skips: &mut Skips, jump: Duration, bytes_a_second: u32) -> f64 {
        let mut all = Duration::ZERO;
        for _ in 0..50_000 {
            let time = match skips.way(PACKET) {
                Some(Way::ReadOn) => Duration::from_secs(PACKET) / bytes_a_second,
                _ => jump,
            };
            skips.took(PACKET, time);
            all += time;
        }
        all.as_secs_f64()
    }

    #[test]
    fn the_faster_way_is_kept() {
        // A hard disk: 400 seconds with jumps, and 100 without.
        let disk = (Duration::from_millis(8), 100_000_000);
        let found = seconds(&mut Skips::default(), disk.0, disk.1);
        assert!((100.0..110.0).contains(&found), "a hard disk: {found}");
        // A network drive: 25 seconds with jumps.
        let drive = (Duration::from_micros(500), 100_000_000);
        let found = seconds(&mut Skips::default(), drive.0, drive.1);
        assert!((25.0..28.0).contains(&found), "a network drive: {found}");
    }

    #[test]
    fn a_wrong_start_does_not_last() {
        // All of it is in memory, where jumps take no time.
        let mut skips = Skips::default();
        seconds(&mut skips, Duration::ZERO, 1_000_000_000);
        let found = seconds(&mut skips, Duration::from_millis(8), 100_000_000);
        assert!(found < 115.0, "the disk was noticed after {found} s");
    }

    #[test]
    fn short_and_very_long_ways_are_jumped() {
        let mut skips = Skips::default();
        skips.took(TRIAL, Duration::from_secs(1));
        assert_eq!(skips.way(PACKET), Some(Way::ReadOn), "the second try");
        assert_eq!(skips.way(100), None, "most of these are in the buffer");
        assert_eq!(skips.way(LONGEST + 1), None, "such as an attached file");
    }
}

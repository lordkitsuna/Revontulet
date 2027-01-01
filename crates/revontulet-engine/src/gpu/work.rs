//! How long a pass takes, and how to cut one that takes too long.
//!
//! The unit is the time that a simple shader takes for a sample. It is a rough guess: what counts is
//! that no part keeps a slow GPU busy for seconds.

use std::ops::Range;

use crate::gpu::picture::GROUP_SIDE;

/// So many reads of a shader take as long as all of a simple one.
const SIMPLE_READS: usize = 32;

/// What one part of a pass may take. On an Arc A750 that is 26 milliseconds of a neural network, so
/// a GPU that is forty times slower needs a second. Smaller parts cost a fast GPU noticeable time.
const MOST_WORK: usize = 256_000_000;

/// What a row of `width` samples takes.
pub(crate) fn of_row(width: usize, reads_per_sample: usize) -> usize {
    width.saturating_mul(reads_per_sample.div_ceil(SIMPLE_READS).max(1))
}

/// Cuts a picture into parts that do not take too long. Each but the last has whole workgroups.
pub(crate) fn parts(height: usize, row_work: usize) -> impl Iterator<Item = Range<usize>> {
    let rows = MOST_WORK / row_work.max(1) / GROUP_SIDE * GROUP_SIDE;
    let rows = rows.max(GROUP_SIDE);
    (0..height)
        .step_by(rows)
        .map(move |first| first..height.min(first + rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_work_stays_whole() {
        let row_work = of_row(7680, 16);
        let mut parts = parts(4320, row_work);
        assert_eq!(parts.next(), Some(0..4320), "8K");
        assert_eq!(parts.next(), None, "only one part");
    }

    #[test]
    fn long_work_is_cut_between_workgroups() {
        for (width, height, reads) in [(1920, 540, 25_000), (7680, 4321, 90_000), (9, 30, 1 << 40)]
        {
            let row_work = of_row(width, reads);
            let parts: Vec<_> = parts(height, row_work).collect();
            assert!(parts.len() > 1, "{width}x{height} is long");
            let mut next = 0;
            for part in &parts {
                assert_eq!(part.start, next, "{width}x{height}: every row once");
                assert_eq!(part.start % GROUP_SIDE, 0, "{width}x{height}: whole groups");
                let is_small = part.len() <= GROUP_SIDE || row_work * part.len() <= MOST_WORK;
                assert!(is_small, "{width}x{height}: {part:?} takes too long");
                next = part.end;
            }
            assert_eq!(next, height, "{width}x{height}: every row");
        }
    }
}

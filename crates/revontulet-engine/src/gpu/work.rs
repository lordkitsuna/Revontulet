//! How long a pass takes, and how to cut one that takes too long.
//!
//! The unit is the time that a simple shader takes for a sample. It is a rough guess: what counts is
//! that no part keeps a slow GPU busy for seconds.

use std::ops::Range;

use revontulet_vulkan::MAX_GROUPS;

/// So many reads of a shader take as long as all of a simple one.
const SIMPLE_READS: usize = 32;

/// What one part of a pass may take. On an Arc A750 that is 26 milliseconds of a neural network, so
/// a GPU that is forty times slower needs a second. Smaller parts cost a fast GPU noticeable time.
const MOST_WORK: usize = 256_000_000;

/// What a row of `width` samples takes.
pub(crate) fn of_row(width: usize, reads_per_sample: usize) -> usize {
    width.saturating_mul(reads_per_sample.div_ceil(SIMPLE_READS).max(1))
}

/// Cuts a picture into parts that do not take too long, and that a GPU can count. Each but the last
/// has whole workgroups, which make `group_rows` rows.
pub(crate) fn parts(
    height: usize,
    row_work: usize,
    group_rows: usize,
) -> impl Iterator<Item = Range<usize>> {
    let groups = MOST_WORK / row_work.max(1) / group_rows;
    let rows = groups.clamp(1, MAX_GROUPS as usize) * group_rows;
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
        let mut parts = parts(4320, row_work, 8);
        assert_eq!(parts.next(), Some(0..4320), "8K");
        assert_eq!(parts.next(), None, "only one part");
    }

    #[test]
    fn long_work_is_cut_between_workgroups() {
        for (width, height, reads, group_rows) in [
            (1920, 540, 25_000, 8),
            (1920, 540, 25_000, 3),
            (7680, 4321, 90_000, 8),
            (9, 30, 1 << 40, 8),
            // More groups than a GPU can count.
            (1, 200_000, 1, 1),
        ] {
            let row_work = of_row(width, reads);
            let parts: Vec<_> = parts(height, row_work, group_rows).collect();
            assert!(parts.len() > 1, "{width}x{height} is long");
            let mut next = 0;
            for part in &parts {
                assert_eq!(part.start, next, "{width}x{height}: every row once");
                assert_eq!(part.start % group_rows, 0, "{width}x{height}: whole groups");
                let is_small = part.len() <= group_rows || row_work * part.len() <= MOST_WORK;
                let groups = part.len().div_ceil(group_rows);
                assert!(groups <= 65_535, "{width}x{height}: {groups} groups");
                assert!(is_small, "{width}x{height}: {part:?} takes too long");
                next = part.end;
            }
            assert_eq!(next, height, "{width}x{height}: every row");
        }
    }
}

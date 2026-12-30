//! Where the blocks of a plane are.

/// The blocks in one direction, rows or columns. The first ones begin before the plane, so
/// that as many cover its edges as its middle.
///
/// Blocks fall into groups, each of which covers the plane without overlaps. A group's
/// blocks are `groups * step` samples apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Blocks {
    /// Where the first block of the first group begins: 0 or before the plane.
    pub start: isize,
    /// How far apart blocks begin.
    pub step: usize,
    pub groups: usize,
    /// How many blocks each group has.
    pub count: usize,
}

impl Blocks {
    /// `length` is the number of rows or columns of the plane.
    pub(crate) fn new(length: usize, block_size: usize, overlap: usize) -> Self {
        let step = block_size - overlap;
        // The original pads the plane to a multiple of the block size and more.
        let padded = length.next_multiple_of(block_size) + 2 * step.max(overlap);
        let mut before = (padded - length) / 2;
        // Blocks that end before the plane do nothing.
        while before >= block_size {
            before -= step;
        }
        let groups = block_size.div_ceil(step);
        Self {
            start: -isize::try_from(before).expect("a block is small"),
            step,
            groups,
            count: (length + before).div_ceil(groups * step),
        }
    }
}

/// The place of a sample before or beyond the ends, mirrored at the outermost one.
pub(crate) fn mirrored(place: isize, length: usize) -> usize {
    if length == 1 {
        return 0;
    }
    let last = length - 1;
    let folded = place.unsigned_abs() % (2 * last);
    folded.min(2 * last - folded)
}

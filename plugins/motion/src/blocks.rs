//! How a picture is cut into blocks.

/// Square blocks in rows and columns, which may overlap. Together they cover the whole picture,
/// so the last ones can reach beyond it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Blocks {
    /// Samples along each side of a block.
    pub size: usize,
    /// From one block to the next.
    pub step: usize,
    /// How many there are in a row, and in a column.
    pub across: usize,
    pub down: usize,
}

impl Blocks {
    pub(crate) fn new(size: usize, overlap: usize, width: usize, height: usize) -> Self {
        let step = size - overlap;
        let count = |length: usize| length.saturating_sub(overlap).div_ceil(step).max(1);
        Self {
            size,
            step,
            across: count(width),
            down: count(height),
        }
    }

    pub(crate) fn overlap(&self) -> usize {
        self.size - self.step
    }
}

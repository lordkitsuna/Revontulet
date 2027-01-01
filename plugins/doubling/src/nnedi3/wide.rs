//! The rows that are there, as floats and with more samples around them.

use revontulet_api::Sample;

use crate::KeptField;
use crate::kept::Kept;

/// How many samples there are on both sides of a row.
pub(crate) const REACH: usize = 32;

/// Beyond its edges the picture is mirrored, without repeating the last sample.
pub(crate) struct Wide {
    rows: Vec<Vec<f32>>,
}

/// Where a place beyond the edges is in the mirror.
fn mirrored(at: isize, length: usize) -> usize {
    let last = length - 1;
    let at = at.unsigned_abs();
    // Very small planes would need a second mirror. Their last sample repeats instead.
    if at > last {
        (2 * last).saturating_sub(at)
    } else {
        at
    }
}

impl Wide {
    pub(crate) fn new<T: Sample + Into<f32>>(kept: &Kept<'_, T>) -> Self {
        let widened = |row: &&[T]| {
            let reach = REACH as isize;
            let places = -reach..row.len() as isize + reach;
            places.map(|x| row[mirrored(x, row.len())].into()).collect()
        };
        Self {
            rows: kept.rows.iter().map(widened).collect(),
        }
    }

    /// The row right above a missing one. It can be beyond the edge.
    pub(crate) fn above(&self, missing: usize, field: KeptField) -> isize {
        missing as isize - field.first_row() as isize
    }

    /// A row with [`REACH`] more samples on both sides.
    pub(crate) fn row(&self, row: isize) -> &[f32] {
        &self.rows[mirrored(row, self.rows.len())]
    }
}

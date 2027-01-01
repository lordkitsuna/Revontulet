//! What each tile of a frame does for the others: together they make the mean of a whole picture.

use std::ops::Range;

use super::layer::Network;
use super::operation::Operation;
use super::operation::Program;
use crate::tiles::Span;
use crate::tiles::Tiles;

/// How a network works on a tile.
#[derive(Clone, Debug)]
pub(crate) struct Part {
    /// Of each picture.
    pub sizes: Vec<[usize; 2]>,
    /// For each operation that is a mean, what this tile adds to it.
    pub shares: Vec<Option<Share>>,
}

/// The samples of a picture that no other tile counts, though others may have them too.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Share {
    pub across: Range<usize>,
    pub down: Range<usize>,
    /// How many samples all tiles count.
    pub total: f32,
}

impl Network {
    /// One for each tile. `None` if it does not take tiles of their size.
    pub(crate) fn parts(&self, tiles: &Tiles) -> Option<Vec<Part>> {
        let units = self.program.units();
        let mut parts = Vec::new();
        for tile in tiles.all() {
            let sizes = self.sizes(tile.map(Span::size))?;
            let share = |operation: &Operation| {
                let &Operation::Mean { source } = operation else {
                    return None;
                };
                let [across, down] = [0, 1].map(|axis| {
                    let unit = units[source].map_or(1.0, |unit| unit[axis]);
                    counted(tile[axis], unit, sizes[source][axis])
                });
                Some(Share {
                    across,
                    down,
                    total: 0.0,
                })
            };
            let shares = self.program.operations.iter().map(share).collect();
            parts.push(Part { sizes, shares });
        }
        for number in 0..self.program.operations.len() {
            let shares = parts.iter().filter_map(|part| part.shares[number].as_ref());
            let total: usize = shares
                .map(|share| share.across.len() * share.down.len())
                .sum();
            for part in &mut parts {
                if let Some(share) = &mut part.shares[number] {
                    share.total = total as f32;
                }
            }
        }
        Some(parts)
    }
}

/// Which samples of a row or column count, in a picture that has `side` of them. One of them stands
/// for `unit` of the frame. What a network adds around the frame counts for the tiles at its edges.
fn counted(span: Span, unit: f64, side: usize) -> Range<usize> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "places in a tile are small, and not less than 0"
    )]
    let place = |at: usize| (((at - span.start) as f64 / unit).round() as usize).min(side);
    let first = if span.first == 0 {
        0
    } else {
        place(span.first)
    };
    let end = if span.is_last { side } else { place(span.last) };
    first..end
}

impl Program {
    /// The operations, in parts that all tiles have to finish before the next one begins. A mean is
    /// alone in its part.
    pub(crate) fn stages(&self) -> Vec<Range<usize>> {
        let mut stages = Vec::new();
        let mut first = 0;
        for (number, operation) in self.operations.iter().enumerate() {
            if matches!(operation, Operation::Mean { .. }) {
                stages.push(first..number);
                stages.push(number..number + 1);
                first = number + 1;
            }
        }
        stages.push(first..self.operations.len());
        // Nothing is between two means.
        stages.retain(|stage| !stage.is_empty());
        stages
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_sample_counts_once() {
        let span = |start, end, first, last, is_last| Span {
            start,
            end,
            first,
            last,
            is_last,
        };
        // A frame of 100 and a picture of half its size, with 3 more samples at each edge.
        let left = counted(span(0, 60, 0, 48, false), 2.0, 36);
        let right = counted(span(36, 100, 48, 99, true), 2.0, 38);
        assert_eq!(left, 0..24);
        assert_eq!(right, 6..38);
        assert_eq!(left.len() + right.len(), 56);
    }
}

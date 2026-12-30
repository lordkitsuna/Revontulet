//! How blocks fade into each other.

use std::f64::consts::PI;
use std::sync::Arc;

use revontulet_api::PlaneLayout;

use crate::blocks::Blocks;

/// The blocks along one side of a plane.
#[derive(Clone, Debug)]
pub(super) struct Side {
    pub size: usize,
    pub step: usize,
    pub count: usize,
    /// How many times smaller than the first plane it is.
    pub ratio: usize,
    /// How much a block counts for each of the samples it shares with the one before.
    pub rising: Arc<[f32]>,
}

impl Side {
    /// Along the rows and the columns of a plane.
    pub(super) fn both(blocks: &Blocks, layout: PlaneLayout, plane: usize) -> [Self; 2] {
        let (across, down) = match layout {
            PlaneLayout::Yuv420 if plane > 0 => (2, 2),
            PlaneLayout::Yuv422 if plane > 0 => (2, 1),
            _ => (1, 1),
        };
        [
            Self::new(blocks, blocks.across, across),
            Self::new(blocks, blocks.down, down),
        ]
    }

    fn new(blocks: &Blocks, count: usize, ratio: usize) -> Self {
        let overlap = blocks.overlap() / ratio;
        let rising = |at: usize| {
            let angle = PI * (at as f64 + 0.5) / (2 * overlap) as f64;
            angle.sin().powi(2) as f32
        };
        Self {
            size: blocks.size / ratio,
            step: blocks.step / ratio,
            count,
            ratio,
            rising: (0..overlap).map(rising).collect(),
        }
    }

    /// How much block `number` counts for its sample `at`.
    pub(super) fn weight(&self, number: usize, at: usize) -> f32 {
        if number > 0 && at < self.rising.len() {
            self.rising[at]
        } else if number + 1 < self.count && at >= self.step {
            1.0 - self.rising[at - self.step]
        } else {
            1.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers are squared sines of 11.25, 33.75, 56.25 and 78.75 degrees.
    #[test]
    fn blocks_fade_into_each_other() {
        let blocks = Blocks::new(8, 4, 20, 20);
        let side = Side::new(&blocks, blocks.across, 1);
        let rising = [0.038_06, 0.308_66, 0.691_34, 0.961_94];
        for (at, expected) in rising.into_iter().enumerate() {
            assert!((side.weight(1, at) - expected).abs() < 1e-5, "{at}");
            assert!((side.weight(1, at) + side.weight(0, at + 4) - 1.0).abs() < 1e-6);
            assert_eq!(side.weight(0, at), 1.0);
            assert_eq!(side.weight(3, at + 4), 1.0);
        }
    }
}

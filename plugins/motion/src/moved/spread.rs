//! Spreading what is known for blocks over the samples: in between the middles of blocks it
//! changes evenly.

use crate::blocks::Blocks;

/// Where samples are among the middles of blocks, along one side of a plane.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spread {
    size: usize,
    step: usize,
    count: usize,
    /// How many times smaller than the first plane this one is.
    ratio: usize,
}

/// Between two blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Between {
    pub first: usize,
    pub second: usize,
    /// How much the second one counts, out of [`Spread::parts`].
    pub part: i32,
}

impl Spread {
    /// Along the rows and the columns of a plane.
    pub(super) fn both(blocks: &Blocks, ratios: [usize; 2]) -> [Self; 2] {
        let sides = [(blocks.across, ratios[0]), (blocks.down, ratios[1])];
        sides.map(|(count, ratio)| Self {
            size: blocks.size,
            step: blocks.step,
            count,
            ratio,
        })
    }

    /// The parts from one block to the next. Half samples, as the middle of a block is between
    /// two.
    pub(super) fn parts(self) -> i32 {
        2 * self.step as i32
    }

    /// Before the first middle and after the last one, the nearest block counts alone.
    pub(super) fn at(self, sample: usize) -> Between {
        let place = (2 * self.ratio * sample + self.ratio) as i32 - self.size as i32;
        let block = place.div_euclid(self.parts());
        let hold = |block: i32| block.clamp(0, self.count as i32 - 1) as usize;
        Between {
            first: hold(block),
            second: hold(block + 1),
            part: place.rem_euclid(self.parts()),
        }
    }
}

/// WGSL with the same: `spread_block(at)` is the first block, and `spread_part(at)` how much the
/// next one counts, out of `PARTS`. Reading beyond the last block gives that one again.
pub(super) fn text(sides: &[Spread; 2]) -> String {
    let [across, down] = sides;
    format!(
        "
const PARTS = {parts};
fn spread_place(at: vec2<i32>) -> vec2<i32> {{
    let ratio = vec2({}, {});
    return 2 * ratio * at + ratio - {size};
}}
// A negative place is before the middle of the first block.
fn spread_block(at: vec2<i32>) -> vec2<i32> {{
    let place = spread_place(at);
    return (place + PARTS) / PARTS - 1;
}}
fn spread_part(at: vec2<i32>) -> vec2<i32> {{
    return spread_place(at) - spread_block(at) * PARTS;
}}
",
        across.ratio,
        down.ratio,
        parts = across.parts(),
        size = across.size,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The middles of these blocks are at 3.5, 7.5 and 11.5.
    #[test]
    fn it_changes_evenly_between_the_middles() {
        let blocks = Blocks::new(8, 4, 16, 16);
        let [side, _] = Spread::both(&blocks, [1, 1]);
        let between = |first, second, part| Between {
            first,
            second,
            part,
        };
        assert_eq!(side.parts(), 8);
        assert_eq!(side.at(0), between(0, 0, 1));
        assert_eq!(side.at(3), between(0, 0, 7));
        assert_eq!(side.at(4), between(0, 1, 1));
        assert_eq!(side.at(7), between(0, 1, 7));
        assert_eq!(side.at(15), between(2, 2, 7));
        // Sample 2 of a plane half as wide is between samples 4 and 5.
        let [half, _] = Spread::both(&blocks, [2, 1]);
        assert_eq!(half.at(2), between(0, 1, 2));
    }
}

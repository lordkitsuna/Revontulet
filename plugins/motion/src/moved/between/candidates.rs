//! Choosing vectors for the blocks of a new frame, on the CPU. All of it is in whole numbers, so
//! that the GPU chooses the same.

use revontulet_api::Frame;
use revontulet_api::Result;

use super::super::plane::Moved;
use super::timing::Place;
use crate::blocks::Blocks;
use crate::motion::NOTHING_THERE;
use crate::search::levels::Level;

/// How many blocks away the tried vectors are from. Things that move far are far from where the
/// blocks with their vectors are.
pub(super) const DISTANCES: [isize; 3] = [1, 3, 8];

/// What a vector costs for each of these distances, on top of the difference along it.
pub(super) const DISTANCE_COSTS: [i32; 3] = [8192, 16384, 32768];

/// How often blocks try the vectors that those next to them have chosen.
pub(super) const ROUNDS: usize = 4;

/// In those rounds a vector costs this for each quarter of a sample that it differs from that
/// of a block next to it, right and down added. Without that, single blocks pick up anything
/// that happens to look alike.
pub(super) const DISAGREEMENT_COST: i32 = 256;

/// Up to here. Things that move on their own differ by more, and all the same.
pub(super) const MOST_DISAGREEMENT: i32 = 64;

/// The eight blocks next to one, row by row.
const AROUND: [[isize; 2]; 8] = [
    [-1, -1],
    [0, -1],
    [1, -1],
    [-1, 0],
    [1, 0],
    [-1, 1],
    [0, 1],
    [1, 1],
];

/// Vectors in quarters of a sample, from the frame before to the one after.
pub(super) struct Vectors {
    right: Vec<i32>,
    down: Vec<i32>,
    /// Whether both frames show the same scene.
    pub are_usable: bool,
}

/// Which way vectors lead in time.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Way {
    Forward,
    Back,
}

impl Vectors {
    pub(super) fn new(frame: &Frame, way: Way) -> Result<Self> {
        let sign = if way == Way::Forward { 1.0 } else { -1.0 };
        let plane = |plane| -> Result<Vec<i32>> {
            let samples = frame.rows::<f32>(plane)?.flatten();
            Ok(samples.map(|&sample| (sign * sample) as i32).collect())
        };
        let first = frame.rows::<f32>(2)?.flatten().next();
        Ok(Self {
            right: plane(0)?,
            down: plane(1)?,
            are_usable: first.is_some_and(|&difference| difference < NOTHING_THERE),
        })
    }
}

/// What both frames show at a place that is `x` and `y` quarters of a sample from the corner.
fn sample(level: &Level, x: i32, y: i32) -> i32 {
    let (right, down) = (x & 3, y & 3);
    let (x, y) = ((x >> 2) as isize, (y >> 2) as isize);
    let row = |y| level.at(x, y) * (4 - right) + level.at(x + 1, y) * right;
    (row(y) * (4 - down) + row(y + 1) * down + 8) >> 4
}

/// The search for the vectors of a new frame.
pub(super) struct Choice<'frames> {
    pub blocks: &'frames Blocks,
    /// The frame before and the one after.
    pub levels: [Level; 2],
    pub place: Place,
}

/// The block that a vector is looked for, and the best one yet.
struct Best {
    column: isize,
    row: isize,
    vector: [i32; 2],
    least: i32,
}

impl Choice<'_> {
    /// The vector of each block, from the frame before to the one after.
    pub(super) fn vectors(&self, known: &[Vectors; 2]) -> Vec<[i32; 2]> {
        let mut chosen = self.for_each_block(|best| self.choose(best, known));
        for _ in 0..ROUNDS {
            chosen = self.for_each_block(|best| self.agree(best, &chosen));
        }
        chosen
    }

    fn for_each_block(&self, choose: impl Fn(&mut Best)) -> Vec<[i32; 2]> {
        let mut chosen = Vec::with_capacity(self.blocks.across * self.blocks.down);
        for row in 0..self.blocks.down as isize {
            for column in 0..self.blocks.across as isize {
                let mut best = Best {
                    column,
                    row,
                    vector: [0, 0],
                    least: i32::MAX,
                };
                choose(&mut best);
                chosen.push(best.vector);
            }
        }
        chosen
    }

    /// Where the numbers of a block are. Beyond the edges the last block repeats.
    fn index(&self, column: isize, row: isize) -> usize {
        let column = column.clamp(0, self.blocks.across as isize - 1) as usize;
        let row = row.clamp(0, self.blocks.down as isize - 1) as usize;
        row * self.blocks.across + column
    }

    /// Tries the vectors that the blocks around have in both frames.
    fn choose(&self, best: &mut Best, known: &[Vectors; 2]) {
        let mut tried: Vec<[i32; 2]> = Vec::new();
        let mut consider = |right: isize, down: isize, price: i32| {
            let at = self.index(best.column + right, best.row + down);
            for vectors in known {
                let vector = [vectors.right[at], vectors.down[at]];
                if !tried.contains(&vector) {
                    tried.push(vector);
                    self.consider(best, vector, price);
                }
            }
        };
        consider(0, 0, 0);
        for (distance, price) in DISTANCES.into_iter().zip(DISTANCE_COSTS) {
            for down in -1..=1 {
                for right in -1..=1 {
                    consider(right * distance, down * distance, price);
                }
            }
        }
    }

    /// Tries the vectors of the blocks next to one, and prefers those that most have.
    fn agree(&self, best: &mut Best, chosen: &[[i32; 2]]) {
        let own = chosen[self.index(best.column, best.row)];
        let near = AROUND.map(|[right, down]| {
            let at = self.index(best.column + right, best.row + down);
            chosen[at]
        });
        if near.iter().all(|vector| *vector == own) {
            best.vector = own;
            return;
        }
        for (at, vector) in [own].into_iter().chain(near).enumerate() {
            if at > 0 && (vector == own || near[..at - 1].contains(&vector)) {
                continue;
            }
            let apart = near.map(|near| {
                let apart = (near[0] - vector[0]).abs() + (near[1] - vector[1]).abs();
                apart.min(MOST_DISAGREEMENT)
            });
            let price = apart.iter().sum::<i32>() * DISAGREEMENT_COST;
            self.consider(best, vector, price);
        }
    }

    /// Takes a vector if it costs less.
    fn consider(&self, best: &mut Best, vector: [i32; 2], price: i32) {
        let most = best.least - price;
        let difference = self.difference([best.column, best.row], vector, most);
        if difference < most {
            best.vector = vector;
            best.least = difference + price;
        }
    }

    /// How much both frames differ along a vector. It may stop adding up at `most`.
    fn difference(&self, [column, row]: [isize; 2], vector: [i32; 2], most: i32) -> i32 {
        let corner = [column, row].map(|at| (at * self.blocks.step as isize * 4) as i32);
        let to_before = vector.map(|length| (length * self.place.steps() + 512) >> 10);
        let mut sum = 0;
        for y in 0..self.blocks.size as i32 {
            if sum >= most {
                break;
            }
            for x in 0..self.blocks.size as i32 {
                let (x, y) = (corner[0] + 4 * x, corner[1] + 4 * y);
                let (left, top) = (x - to_before[0], y - to_before[1]);
                let before = sample(&self.levels[0], left, top);
                let after = sample(&self.levels[1], left + vector[0], top + vector[1]);
                sum += (before - after).abs();
            }
        }
        sum
    }
}

/// Where the blocks of the new frame are in both others, and how much each counts.
pub(super) fn moved(chosen: &[[i32; 2]], place: Place) -> [Vec<Moved>; 2] {
    let share = place.share();
    [(-share, 1.0 - share), (1.0 - share, share)].map(|(length, share)| {
        let moved = chosen.iter().map(|vector| Moved {
            right: vector[0] as f32 * length,
            down: vector[1] as f32 * length,
            share,
        });
        moved.collect()
    })
}

#[cfg(test)]
mod tests {
    use revontulet_api::ClipInfo;
    use revontulet_api::FrameProperties;
    use revontulet_api::FrameShape;
    use revontulet_api::PlaneLayout;
    use revontulet_api::Rational;
    use revontulet_api::SampleFormat;

    use super::super::timing::Timing;
    use super::*;

    /// Squares that move by 6 samples to the right.
    fn moving(noise: usize) -> [Level; 2] {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 128, 64);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            // Squares of 4 samples, each with a brightness of its own.
            let (x, y) = ((at.x + 200 - 6 * at.frame) / 4, at.y / 4);
            let pattern = (x * 7919 + y * 104_729 + x * y * 31) % 191;
            (pattern + (at.x * 31 + at.y * 17 + at.frame * 7) % (noise + 1)) as f32
        });
        [0, 1].map(|n| {
            let frame = revontulet_testkit::render_frame(&clip, n).expect("it renders");
            Level::first(&frame).expect("8 bits")
        })
    }

    fn halfway() -> Place {
        Timing::new(Rational::new(2, 1)).place(1)
    }

    /// No vectors, but for those `change` sets by the number of the block.
    fn known(blocks: &Blocks, change: impl Fn(usize) -> i32) -> [Vectors; 2] {
        let count = blocks.across * blocks.down;
        [0, 1].map(|_| Vectors {
            right: (0..count).map(&change).collect(),
            down: vec![0; count],
            are_usable: true,
        })
    }

    #[test]
    fn vectors_come_from_blocks_some_way_off() {
        let blocks = Blocks::new(8, 4, 128, 64);
        let choice = Choice {
            blocks: &blocks,
            levels: moving(0),
            place: halfway(),
        };
        let (column, row) = (15, 7);
        for (distance, is_tried) in [(0, true), (1, true), (2, false), (3, true), (8, true)] {
            let source = row * blocks.across + column + distance;
            let known = known(&blocks, |at| if at == source { 24 } else { 0 });
            let mut best = Best {
                column: column as isize,
                row: row as isize,
                vector: [0, 0],
                least: i32::MAX,
            };
            choice.choose(&mut best, &known);
            let expected = if is_tried { 24 } else { 0 };
            assert_eq!(best.vector, [expected, 0], "{distance}");
        }
    }

    /// Nothing differs, so only the prices count.
    #[test]
    fn all_that_is_far_off_costs_the_same() {
        let blocks = Blocks::new(8, 4, 32, 32);
        let choice = Choice {
            blocks: &blocks,
            levels: [Level::grey(32, 32), Level::grey(32, 32)],
            place: halfway(),
        };
        let agreed = |near: [[i32; 2]; 8]| {
            let mut chosen = vec![[0, 0]; blocks.across * blocks.down];
            for ([right, down], vector) in AROUND.into_iter().zip(near) {
                chosen[choice.index(3 + right, 3 + down)] = vector;
            }
            let mut best = Best {
                column: 3,
                row: 3,
                vector: [0, 0],
                least: i32::MAX,
            };
            choice.agree(&mut best, &chosen);
            best.vector
        };
        let (still, middle, far) = ([0, 0], [100, 0], [200, 0]);
        // If the full way counted, the one in the middle would cost the least.
        let near = [still, still, still, middle, middle, far, far, far];
        assert_eq!(agreed(near), still);
        // Here only the ways down differ.
        assert_eq!(agreed([[0, 40]; 8]), [0, 40]);
    }

    /// Vectors all over the place turn into the only one that is right.
    #[test]
    fn blocks_come_to_agree() {
        let blocks = Blocks::new(8, 4, 128, 64);
        let choice = Choice {
            blocks: &blocks,
            levels: moving(20),
            place: halfway(),
        };
        let known_ones = known(&blocks, |at| (at * 37 % 13) as i32 * 4 - 8);
        let vectors = choice.vectors(&known_ones);
        // Away from the edges, where one of the frames shows something else.
        for row in 1..blocks.down - 2 {
            for column in 2..blocks.across - 3 {
                let vector = vectors[row * blocks.across + column];
                assert_eq!(vector, [24, 0], "{column}, {row}");
            }
        }
        // Changes that do not make it worse show here. If one is on purpose, take the new
        // number.
        let wild = known(&blocks, |at| (at * at * 31 % 97) as i32 - 48);
        let bytes: Vec<u8> = choice
            .vectors(&wild)
            .concat()
            .iter()
            .map(|&at| at as u8)
            .collect();
        assert_eq!(revontulet_testkit::crc_32(&bytes), 0x7516_c098);
    }
}

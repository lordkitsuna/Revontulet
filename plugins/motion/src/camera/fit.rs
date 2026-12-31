//! One movement that explains those of most blocks.
//!
//! Movements that two blocks give are tried, and the one that most blocks agree with is best
//! (random sample consensus, Fischler and Bolles 1981). The blocks that agree then make it exact,
//! by least squares.

use super::settings::CameraMoves;

/// How many movements to try.
const TRIES: usize = 512;
/// About how many blocks judge each of them.
const JUDGES: usize = 1024;
/// The best movement is the one with the most blocks that are at most so many samples off. Vectors
/// of half samples are up to 0.35 off by themselves.
const NEAR: f64 = 0.5;
/// Blocks speak for the best movement if they are at most so many samples off. In real pictures,
/// noise and blur make many vectors a little wrong.
const FOR_IT: f64 = 1.5;
/// How many times to choose the blocks that agree anew.
const ROUNDS: usize = 4;

/// Where a block is, from the middle of the picture, and how far it moves, in samples.
#[derive(Clone, Copy, Debug)]
pub(super) struct Moving {
    pub place: [f64; 2],
    pub by: [f64; 2],
}

/// A place `[x, y]` moves by `shift + [along * x - across * y, across * x + along * y]`. So
/// `1 + along` is the size times the cosine of the turn, and `across` the size times its sine.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Movement {
    pub shift: [f64; 2],
    pub along: f64,
    pub across: f64,
}

impl Movement {
    pub(super) fn at(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            self.shift[0] + self.along * x - self.across * y,
            self.shift[1] + self.across * x + self.along * y,
        ]
    }

    /// What undoes it. The picture may not shrink to nothing.
    pub(super) fn inverse(&self) -> Self {
        // As complex numbers, it is a product with `1 + along + across * i` and a sum.
        let size = 1.0 + self.along;
        let square = size * size + self.across * self.across;
        let (size, across) = (size / square, -self.across / square);
        let [right, down] = self.shift;
        Self {
            shift: [across * down - size * right, -across * right - size * down],
            along: size - 1.0,
            across,
        }
    }

    /// This and a part of the other.
    pub(super) fn plus(&self, other: &Self, part: f64) -> Self {
        let sum = |own: f64, other: f64| own + part * other;
        Self {
            shift: [0, 1].map(|side| sum(self.shift[side], other.shift[side])),
            along: sum(self.along, other.along),
            across: sum(self.across, other.across),
        }
    }

    /// Both in one, `first` before this one.
    pub(super) fn after(&self, first: &Self) -> Self {
        let by = self.at(first.shift);
        Self {
            shift: [first.shift[0] + by[0], first.shift[1] + by[1]],
            along: self.along + first.along + self.along * first.along - self.across * first.across,
            across: self.across
                + first.across
                + self.along * first.across
                + self.across * first.along,
        }
    }

    fn explains(&self, block: &Moving, most: f64) -> bool {
        let by = self.at(block.place);
        (by[0] - block.by[0]).hypot(by[1] - block.by[1]) <= most
    }

    /// The one with the least squares of what is left. `None` without blocks.
    fn between(blocks: &[Moving], moves: CameraMoves) -> Option<Self> {
        if blocks.is_empty() {
            return None;
        }
        let mean = |number: fn(&Moving) -> f64| {
            blocks.iter().map(number).sum::<f64>() / blocks.len() as f64
        };
        let [x, y] = [mean(|block| block.place[0]), mean(|block| block.place[1])];
        let [right, down] = [mean(|block| block.by[0]), mean(|block| block.by[1])];
        let (mut spread, mut along, mut across) = (0.0, 0.0, 0.0);
        if moves == CameraMoves::All {
            for block in blocks {
                let [x, y] = [block.place[0] - x, block.place[1] - y];
                let [right, down] = [block.by[0] - right, block.by[1] - down];
                spread += x * x + y * y;
                along += x * right + y * down;
                across += x * down - y * right;
            }
        }
        // One block alone, or many in one place, can only tell a shift.
        if spread > 0.0 {
            along /= spread;
            across /= spread;
        }
        Some(Self {
            shift: [
                right - along * x + across * y,
                down - across * x - along * y,
            ],
            along,
            across,
        })
    }
}

/// `None` if less than `share` of the blocks speak for the best movement.
pub(super) fn fit(blocks: &[Moving], moves: CameraMoves, share: f32) -> Option<Movement> {
    let judges = || blocks.iter().step_by(blocks.len().div_ceil(JUDGES).max(1));
    let mut best = Movement::default();
    let mut most = 0;
    let mut random = 1;
    for _ in 0..TRIES {
        let chosen = [0; 2].map(|_: u8| blocks.get(next(&mut random) % blocks.len().max(1)));
        let [Some(first), Some(second)] = chosen else {
            return None;
        };
        let pair = [*first, *second];
        let tried = match moves {
            CameraMoves::Shift => Movement::between(&pair[..1], moves),
            CameraMoves::All => Movement::between(&pair, moves),
        };
        let Some(tried) = tried else { continue };
        let count = judges().filter(|block| tried.explains(block, NEAR)).count();
        if count > most {
            (best, most) = (tried, count);
        }
    }
    let mut agreeing = Vec::new();
    for _ in 0..ROUNDS {
        agreeing.clear();
        agreeing.extend(blocks.iter().filter(|block| best.explains(block, NEAR)));
        best = Movement::between(&agreeing, moves)?;
    }
    let speaking = blocks
        .iter()
        .filter(|block| best.explains(block, FOR_IT))
        .count();
    (speaking as f32 >= share * blocks.len() as f32).then_some(best)
}

/// Numbers that look random, and are the same every time.
fn next(state: &mut u64) -> usize {
    // Knuth's MMIX generator, whose upper bits are the better ones.
    *state = state
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(1_442_695_040_888_963_407);
    (*state >> 33) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRUTH: Movement = Movement {
        shift: [3.3, -2.1],
        along: 0.013,
        across: -0.02,
    };

    /// Blocks over 640 by 360 samples, of which the first `others` in ten move otherwise. The
    /// vectors are in quarters of a sample.
    fn blocks(truth: Movement, others: usize) -> Vec<Moving> {
        let places = (0..22).flat_map(|row| (0..40).map(move |column| (column, row)));
        let block = |(column, row): (usize, usize)| {
            let place = [column as f64 * 16.0 - 312.0, row as f64 * 16.0 - 172.0];
            let is_other = (column * 7 + row * 3) % 10 < others;
            let by = if is_other {
                [
                    (column * 13 % 31) as f64 - 15.0,
                    (row * 11 % 23) as f64 - 11.0,
                ]
            } else {
                truth.at(place)
            };
            let by = by.map(|by| (by * 4.0).round() / 4.0);
            Moving { place, by }
        };
        places.map(block).collect()
    }

    #[test]
    fn other_things_do_not_disturb_the_camera() {
        for others in [0, 3, 6] {
            let found = fit(&blocks(TRUTH, others), CameraMoves::All, 0.25).expect("it is clear");
            for place in [[-320.0, -180.0], [320.0, 180.0], [0.0, 0.0]] {
                let [found, expected] = [found.at(place), TRUTH.at(place)];
                let off = (found[0] - expected[0]).hypot(found[1] - expected[1]);
                assert!(off < 0.05, "{others}, {place:?}: {off}");
            }
        }
    }

    #[test]
    fn a_shift_neither_turns_nor_grows() {
        let truth = Movement {
            shift: [3.25, -2.0],
            ..Movement::default()
        };
        let found = fit(&blocks(truth, 3), CameraMoves::Shift, 0.25);
        let found = found.expect("it is clear");
        // Some of the others move nearly like it by chance.
        for side in 0..2 {
            assert!(
                (found.shift[side] - truth.shift[side]).abs() < 0.01,
                "{found:?}"
            );
        }
        assert_eq!((found.along, found.across), (0.0, 0.0));
    }

    #[test]
    fn two_movements_become_one() {
        let first = Movement {
            shift: [-1.0, 4.0],
            along: -0.1,
            across: 0.2,
        };
        let place = [30.0, -50.0];
        let by = first.at(place);
        let between = [place[0] + by[0], place[1] + by[1]];
        let then = TRUTH.at(between);
        let found = TRUTH.after(&first).at(place);
        for side in 0..2 {
            assert!((found[side] - by[side] - then[side]).abs() < 1e-9, "{side}");
        }
    }

    #[test]
    fn an_inverse_undoes_a_movement() {
        let large = Movement {
            shift: [-1.0, 4.0],
            along: -0.4,
            across: 0.7,
        };
        for movement in [TRUTH, large] {
            for both in [
                movement.inverse().after(&movement),
                movement.after(&movement.inverse()),
            ] {
                let [right, down] = both.at([30.0, -50.0]);
                assert!(right.hypot(down) < 1e-9, "{both:?}");
            }
        }
    }

    #[test]
    fn too_few_blocks_tell_nothing() {
        let blocks = blocks(TRUTH, 6);
        assert!(fit(&blocks, CameraMoves::All, 0.35).is_some(), "0.4 agree");
        assert_eq!(fit(&blocks, CameraMoves::All, 0.65), None, "of 0.6 at most");
        assert_eq!(fit(&[], CameraMoves::All, 0.0), None, "there are none");
    }

    /// As in real pictures.
    #[test]
    fn vectors_can_be_a_little_wrong() {
        let mut blocks = blocks(TRUTH, 0);
        for (at, block) in blocks.iter_mut().enumerate() {
            block.by[0] += (at * 7 % 19) as f64 / 10.0 - 0.9;
            block.by[1] += (at * 11 % 17) as f64 / 10.0 - 0.8;
        }
        let found = fit(&blocks, CameraMoves::All, 0.8).expect("most are near it");
        let near = |block: &&Moving| found.explains(block, NEAR);
        assert!(
            blocks.iter().filter(near).count() < blocks.len() / 2,
            "few are very near"
        );
        let [found, expected] = [found.at([0.0; 2]), TRUTH.at([0.0; 2])];
        let off = (found[0] - expected[0]).hypot(found[1] - expected[1]);
        assert!(off < 0.4, "{off}");
    }

    #[test]
    fn a_single_block_tells_a_shift() {
        let block = Moving {
            place: [9.0, 5.0],
            by: [2.0, 1.0],
        };
        let found = fit(&[block], CameraMoves::All, 1.0).expect("it agrees with itself");
        assert_eq!(found.shift, [2.0, 1.0]);
        assert_eq!((found.along, found.across), (0.0, 0.0));
    }
}

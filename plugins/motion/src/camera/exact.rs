//! Makes a movement exact, from sums over the cells of a picture.

use super::fit::Movement;
use super::settings::CameraMoves;
use super::slopes;
use super::slopes::CELL;
use super::slopes::DOWN_CHANGE;
use super::slopes::DOWN_DOWN;
use super::slopes::RIGHT_CHANGE;
use super::slopes::RIGHT_DOWN;
use super::slopes::RIGHT_RIGHT;
use super::slopes::SQUARES;
use super::slopes::SUMS;

/// How many times to weigh the cells anew.
const ROUNDS: usize = 5;
/// Cells that are less than so many samples off are all the same.
const FLOOR: f64 = 0.02;
/// A correction by more than so many samples is a mistake, as the vectors are closer.
const MOST: f64 = 2.0;

struct Cell<'sums> {
    /// Its middle, from that of the picture. The unit is half the longer side.
    place: [f64; 2],
    sums: &'sums [f32],
}

impl Cell<'_> {
    fn sum(&self, which: usize) -> f64 {
        self.sums[which].into()
    }

    /// About how far the cell still is off if it moves by this, squared: what is left of the
    /// difference, by how much a movement of one sample changes.
    fn off(&self, [right, down]: [f64; 2]) -> f64 {
        let gained = right * self.sum(RIGHT_CHANGE) + down * self.sum(DOWN_CHANGE);
        let curved = right * right * self.sum(RIGHT_RIGHT)
            + 2.0 * right * down * self.sum(RIGHT_DOWN)
            + down * down * self.sum(DOWN_DOWN);
        let left = self.sum(SQUARES) - 2.0 * gained + curved;
        left.max(0.0) / (self.sum(RIGHT_RIGHT) + self.sum(DOWN_DOWN))
    }
}

/// The movement after `known`, if the picture that `known` gave has these `sums`.
pub(super) fn exact(
    known: Movement,
    sums: &[f32],
    size: [usize; 2],
    moves: CameraMoves,
) -> Movement {
    let unit = size[0].max(size[1]) as f64 / 2.0;
    let [across, _] = slopes::cells(size);
    let textures = slopes::textures(sums);
    let all = sums.as_chunks::<SUMS>().0.iter().zip(textures).enumerate();
    let textured = all.filter_map(|(at, (sums, texture))| {
        texture?;
        let middle = |cell: usize, length: usize| {
            ((cell * CELL + CELL / 2) as f64 - length as f64 / 2.0) / unit
        };
        let place = [middle(at % across, size[0]), middle(at / across, size[1])];
        Some(Cell { place, sums })
    });
    // What comes from beyond the picture has no true slopes.
    let is_seen = |cell: &Cell<'_>| {
        let place = cell.place.map(|place| place * unit);
        let by = known.at(place);
        (0..2).all(|side| {
            let most = size[side] as f64 / 2.0 - CELL as f64 / 2.0 - 2.0;
            place[side].abs() <= most && (place[side] + by[side]).abs() <= most
        })
    };
    let cells: Vec<Cell<'_>> = textured.filter(is_seen).collect();
    let mut ranked: Vec<f64> = cells.iter().map(|cell| cell.off([0.0; 2])).collect();
    ranked.sort_by(f64::total_cmp);
    // Most cells can show something else, but a good part follows the known movement already.
    let Some(usual) = ranked.get(ranked.len() / 5) else {
        return known;
    };
    let usual = usual.max(FLOOR * FLOOR);
    let mut found = Movement::default();
    for _ in 0..ROUNDS {
        // The farther off a cell is, the less it counts (Geman and McClure's weights).
        let weight = |cell: &Cell<'_>| {
            let part = cell.off(found.at(cell.place)) / (4.0 * usual);
            1.0 / ((1.0 + part) * (1.0 + part))
        };
        let Some(better) = solve(&cells, weight, moves) else {
            return known;
        };
        found = better;
    }
    let farthest = found.along.hypot(found.across) + found.shift[0].hypot(found.shift[1]);
    if farthest > MOST {
        return known;
    }
    found.along /= unit;
    found.across /= unit;
    known.after(&found)
}

/// The correction with the least squares. `None` if the picture has too little in it to tell.
fn solve(
    cells: &[Cell<'_>],
    weight: impl Fn(&Cell<'_>) -> f64,
    moves: CameraMoves,
) -> Option<Movement> {
    let count = if moves == CameraMoves::Shift { 2 } else { 4 };
    // Each row is an equation for the shift, `along` and `across`, with its result at the end.
    let mut equations = [[0.0; 5]; 4];
    for cell in cells {
        let weight = weight(cell);
        let [x, y] = cell.place;
        // What each unknown adds to the movement to the right and down.
        let effects = [[1.0, 0.0], [0.0, 1.0], [x, y], [-y, x]];
        for (equation, [right, down]) in equations.iter_mut().zip(effects) {
            let slopes = [
                right * cell.sum(RIGHT_RIGHT) + down * cell.sum(RIGHT_DOWN),
                right * cell.sum(RIGHT_DOWN) + down * cell.sum(DOWN_DOWN),
            ];
            for (number, effect) in equation.iter_mut().zip(effects) {
                *number += weight * (slopes[0] * effect[0] + slopes[1] * effect[1]);
            }
            equation[4] += weight * (right * cell.sum(RIGHT_CHANGE) + down * cell.sum(DOWN_CHANGE));
        }
    }
    let least = 1e-6 * equations[0][0].max(equations[1][1]);
    // Gauss and Jordan's elimination. The equations of least squares can be taken in any order, as
    // their numbers on the diagonal never get negative.
    for at in 0..count {
        let pivot = equations[at];
        if pivot[at] <= least {
            return None;
        }
        for (other, equation) in equations.iter_mut().enumerate().take(count) {
            if other == at {
                continue;
            }
            let share = equation[at] / pivot[at];
            for (number, pivot) in equation.iter_mut().zip(pivot) {
                *number -= share * pivot;
            }
        }
    }
    let result = |at: usize| {
        if at < count {
            equations[at][4] / equations[at][at]
        } else {
            0.0
        }
    };
    Some(Movement {
        shift: [result(0), result(1)],
        along: result(2),
        across: result(3),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [usize; 2] = [320, 192];

    /// The sums of cells whose slopes are known, for a correction of `truth`. One cell in
    /// `others` shows something else.
    fn sums(truth: Movement, others: usize) -> Vec<f32> {
        let [across, down] = slopes::cells(SIZE);
        let cell = |at: usize| {
            let place = [
                (at % across * CELL + CELL / 2) as f64 - 160.0,
                (at / across * CELL + CELL / 2) as f64 - 96.0,
            ];
            let [right, below] = truth.at(place);
            let [rr, rd, dd] = [0.9, 0.2 * (at % 3) as f64, 0.5 + 0.1 * (at % 4) as f64];
            let change = [right * rr + below * rd, right * rd + below * dd];
            let squares = right * change[0] + below * change[1];
            if at.is_multiple_of(others) {
                return [rr, rd, dd, 9.0, -3.0, 2.5];
            }
            [rr, rd, dd, squares, change[0], change[1]]
        };
        let all = (0..across * down).flat_map(cell);
        all.map(|number| number as f32).collect()
    }

    fn assert_close(found: Movement, expected: Movement, most: f64) {
        for place in [[-160.0, -96.0], [160.0, 96.0]] {
            let [found, expected] = [found.at(place), expected.at(place)];
            let off = (found[0] - expected[0]).hypot(found[1] - expected[1]);
            assert!(off < most, "{off} at {place:?}");
        }
    }

    #[test]
    fn a_small_correction_is_found() {
        let truth = Movement {
            shift: [0.21, -0.13],
            along: 0.0011,
            across: -0.0007,
        };
        let known = Movement::default();
        let found = exact(known, &sums(truth, 1000), SIZE, CameraMoves::All);
        assert_close(found, truth, 1e-4);
        let found = exact(known, &sums(truth, 6), SIZE, CameraMoves::All);
        assert_close(found, truth, 0.02);
    }

    /// The correction comes first, as the picture was already moved by what is known.
    #[test]
    fn a_correction_goes_before_what_is_known() {
        let known = Movement {
            shift: [1.0, 0.0],
            along: -0.2,
            across: 0.1,
        };
        let truth = Movement {
            shift: [0.9, -0.8],
            ..Movement::default()
        };
        let found = exact(known, &sums(truth, 1000), SIZE, CameraMoves::Shift);
        assert_close(found, known.after(&truth), 1e-3);
    }

    /// Here a place 60 samples to the left was moved, so what is left of it comes from beyond.
    #[test]
    fn what_comes_from_beyond_does_not_count() {
        let known = Movement {
            shift: [-60.0, 0.0],
            ..Movement::default()
        };
        let truth = Movement {
            shift: [0.2, 0.1],
            ..Movement::default()
        };
        let mut sums = sums(truth, 1000);
        let [across, _] = slopes::cells(SIZE);
        for (at, sums) in sums.as_chunks_mut::<SUMS>().0.iter_mut().enumerate() {
            if at % across < 4 {
                (sums[RIGHT_CHANGE], sums[DOWN_CHANGE]) = (-0.2, 0.3);
            }
        }
        let found = exact(known, &sums, SIZE, CameraMoves::Shift);
        assert_close(found, known.after(&truth), 1e-4);
    }

    #[test]
    fn a_shift_stays_a_shift() {
        let truth = Movement {
            shift: [0.21, -0.13],
            ..Movement::default()
        };
        let found = exact(
            Movement::default(),
            &sums(truth, 1000),
            SIZE,
            CameraMoves::Shift,
        );
        assert_close(found, truth, 1e-4);
        assert_eq!((found.along, found.across), (0.0, 0.0));
    }

    #[test]
    fn what_cannot_be_trusted_changes_nothing() {
        let known = Movement {
            shift: [3.0, 1.0],
            ..Movement::default()
        };
        let far = Movement {
            shift: [5.0, 0.0],
            ..Movement::default()
        };
        let [across, down] = slopes::cells(SIZE);
        let flat = vec![0.0; across * down * SUMS];
        for sums in [sums(far, 1000), flat] {
            assert_eq!(exact(known, &sums, SIZE, CameraMoves::All), known);
        }
    }
}

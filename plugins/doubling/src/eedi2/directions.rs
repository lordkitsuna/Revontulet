//! The direction of each edge, in the rows that are there.

use super::grid::Grid;
use super::numbers::Near;
use super::numbers::Numbers;

/// The largest reach.
const FARTHEST: isize = 29;
/// How many directions there are, left and right.
const DIRECTIONS: usize = 59;

/// The samples around a place, from two rows above to two rows below. One more to each side than
/// the largest reach.
struct Rows([[i32; DIRECTIONS + 2]; 5]);

impl Rows {
    fn new(source: &Grid, x: isize, y: isize) -> Self {
        Self([-2, -1, 0, 1, 2].map(|row| source.row_around(x, y + row)))
    }

    /// How much the three samples in the middle of a row differ from three of another, for all
    /// directions from the left to the right. Rows are counted from the middle one.
    fn differ(&self, row: isize, other: isize) -> [i32; DIRECTIONS] {
        let (own, other) = (&self.0[(row + 2) as usize], &self.0[(other + 2) as usize]);
        let mut sums = [0; DIRECTIONS];
        for (at, &own) in own[FARTHEST as usize..][..3].iter().enumerate() {
            for (sum, sample) in sums.iter_mut().zip(&other[at..]) {
                *sum += (own - sample).abs();
            }
        }
        sums
    }
}

/// The best direction so far, and how much the rows differ along it.
#[derive(Clone, Copy)]
struct Best {
    direction: Option<i32>,
    difference: i32,
}

impl Best {
    fn new(difference: i32) -> Self {
        Self {
            direction: None,
            difference,
        }
    }

    fn consider(&mut self, direction: i32, difference: i32) {
        if difference < self.difference {
            *self = Self {
                direction: Some(direction),
                difference,
            };
        }
    }
}

/// A map of directions.
pub(crate) fn found(source: &Grid, edges: &Grid, numbers: &Numbers) -> Grid {
    Grid::made(source.width, source.height, |x, y| {
        let is_inside = source.has_columns_beside(x) && source.has_rows_beside(y);
        let is_edge = |right| edges.at(x + right, y) == 1;
        if is_inside && is_edge(0) && (is_edge(-1) || is_edge(1)) {
            direction(source, edges, (x, y), numbers)
        } else {
            numbers.none
        }
    })
}

fn direction(source: &Grid, edges: &Grid, (x, y): (isize, isize), numbers: &Numbers) -> i32 {
    let rows = Rows::new(source, x, y);
    let has_edge = |row: isize, right: isize| {
        [-1, 0, 1]
            .into_iter()
            .any(|at| edges.at(x + at + right, y + row) == 1)
    };
    let (width, height) = (source.width as isize, source.height as isize);
    let here = source.at(x, y);
    let least = (here - source.at(x, y + 1)).abs() + (here - source.at(x, y - 1)).abs();
    let long = Best::new((numbers.noise * 19).min(least * 9));
    let short = Best::new((numbers.noise * 13).min(least * 6));
    // From this row to those beside it, then with one more row above or below, and then only up
    // and only down.
    let (mut both, mut above, mut below, mut up, mut down) = (short, long, long, short, short);
    let upwards = [rows.differ(0, -1), rows.differ(1, 0)];
    let downwards = [rows.differ(0, 1), rows.differ(-1, 0)];
    let above_up = rows.differ(-1, -2);
    let above_down = rows.differ(-2, -1);
    let below_up = rows.differ(2, 1);
    let below_down = rows.differ(1, 2);
    let reach = numbers.reach as isize;
    for right in (1 - x).max(-reach)..=(width - 2 - x).min(reach) {
        let is_possible =
            (y == 1 || has_edge(-1, right)) && (y == height - 2 || has_edge(1, -right));
        if !is_possible {
            continue;
        }
        let direction = right as i32;
        let (to_right, to_left) = ((FARTHEST + right) as usize, (FARTHEST - right) as usize);
        let mut upwards = upwards[0][to_right] + upwards[1][to_right];
        let mut downwards = downwards[0][to_left] + downwards[1][to_left];
        let difference = upwards + downwards;
        both.consider(direction, difference);
        if y > 1 {
            let (back, further) = (above_down[to_left], above_up[to_right]);
            above.consider(direction, difference + back + further);
            upwards += further;
            downwards += back;
        }
        if y < height - 2 {
            let (back, further) = (below_up[to_right], below_down[to_left]);
            below.consider(direction, difference + back + further);
            upwards += back;
            downwards += further;
        }
        up.consider(direction, upwards);
        down.consider(direction, downwards);
    }
    let near = Near::new([above, both, below, up, down].map(|best| best.direction));
    if near.count() < 2 {
        return numbers.straight;
    }
    let middle = near.middle();
    let limit = numbers.limits[middle.unsigned_abs() as usize] >> numbers.shift;
    let alike = near.alike(middle, (limit / 4).max(2));
    if alike.count < 2 {
        return numbers.straight;
    }
    numbers.straight + ((alike.sum / alike.count as i32) << (2 + numbers.shift))
}

/// Removes directions that lead along others, or out of the edges, both ways.
pub(crate) fn checked(map: &Grid, edges: &Grid, numbers: &Numbers) -> Grid {
    let none = numbers.none;
    Grid::made(map.width, map.height, |x, y| {
        let here = map.at(x, y);
        let is_inside = map.has_columns_beside(x) && map.has_rows_beside(y);
        if !is_inside || here == none || edges.at(x, y) == 0 {
            return here;
        }
        let quarter = (here - numbers.straight) / 4;
        let limit = (quarter.abs() * 2).max(12 << numbers.shift);
        let distance = (quarter >> numbers.shift) as isize;
        // From this column so far to the side, in this row and the one so far down.
        let is_wrong = |distance: isize, down: isize| {
            let first = (-x).max(distance.min(0));
            let last = (map.width as isize - 1 - x).min(distance.max(0));
            (first..=last).any(|right| {
                let (own, other) = (map.at(x + right, y), map.at(x + right, y + down));
                let is_far = |found: i32| found != none && (found - here).abs() > limit;
                is_far(own) || is_far(other) || (own == none && other == none)
            })
        };
        if is_wrong(distance, -1) && is_wrong(-distance, 1) {
            none
        } else {
            here
        }
    })
}

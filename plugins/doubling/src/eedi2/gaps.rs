//! Making the samples between the rows.

use super::grid::Grid;
use super::numbers::LONGEST_GAP;
use super::numbers::Numbers;
use super::tidied;

/// Gives a run of edges without directions those between the ones at both of its ends.
pub(crate) fn filled(map: &Grid, edges: &Grid, numbers: &Numbers) -> Grid {
    let none = numbers.none;
    let width = map.width as isize;
    Grid::made(map.width, map.height, |x, y| {
        if map.at(x, y) != none || !tidied::is_between(edges, x, y) {
            return map.at(x, y);
        }
        // The nearest direction, unless the edge ends before.
        let end = |step: isize| {
            let places = (1..=LONGEST_GAP as isize).map(|distance| x + step * distance);
            for at in places.take_while(|at| (0..width).contains(at)) {
                if map.at(at, y) != none {
                    return Some(at);
                }
                if edges.at(at, y) == 0 && edges.at(at, y + 1) == 0 {
                    return None;
                }
            }
            None
        };
        let (Some(first), Some(last)) = (end(-1), end(1)) else {
            return none;
        };
        if last - first - 1 > LONGEST_GAP as isize {
            return none;
        }
        let (from, to) = (map.at(first, y), map.at(last, y));
        // How much the directions above or below the run differ, if all are there.
        let spread = |row: isize, edge_rows: isize| {
            if !(0..map.height as isize).contains(&row) {
                return None;
            }
            let mut range: Option<(i32, i32)> = None;
            for at in first..=last {
                let found = map.at(at, row);
                let is_edge = edges.at(at, edge_rows) == 1 || edges.at(at, edge_rows + 1) == 1;
                if found == none || !is_edge {
                    return None;
                }
                let (least, most) = range.unwrap_or((found, found));
                range = Some((least.min(found), most.max(found)));
            }
            range.map(|(least, most)| most - least)
        };
        let (above, below) = (spread(y - 1, y - 1), spread(y + 1, y + 1));
        let steepest = (from - numbers.straight)
            .abs()
            .max((to - numbers.straight).abs());
        let limit = (steepest / 4)
            .max(8 << numbers.shift)
            .max(above.unwrap_or(0))
            .max(below.unwrap_or(0));
        let length = (last - first) as i32;
        let is_short = length - 1 <= (steepest >> (2 + numbers.shift)).min(6);
        if (to - from).abs() > limit || !(is_short || above.is_some() || below.is_some()) {
            return none;
        }
        let place = (x - first) as i32 - 1;
        from + (2 * place * (to - from) + length) / (2 * length)
    })
}

/// The mean of the rows above and below a gap.
pub(crate) fn mean_above_below(source: &Grid, x: isize, y: isize) -> i32 {
    (source.at(x, y) + source.at(x, y + 1) + 1) / 2
}

/// A sample, and the direction that it was made along.
struct Made {
    sample: i32,
    direction: i32,
}

/// The samples of all gaps, and a map of the directions used.
pub(crate) struct Interpolated {
    pub samples: Grid,
    pub used: Grid,
}

/// `map` is that of the rows that are there, and `wide` that of the gaps.
pub(crate) fn interpolated(
    source: &Grid,
    map: &Grid,
    wide: &Grid,
    numbers: &Numbers,
) -> Interpolated {
    let mut used = Vec::with_capacity(wide.numbers().len());
    let samples = Grid::made(wide.width, wide.height, |x, y| {
        let made = made(source, map, wide, (x, y), numbers);
        used.push(made.direction);
        made.sample
    });
    let mut used = used.into_iter();
    let used = Grid::made(wide.width, wide.height, |_, _| {
        used.next().expect("there is one for each sample")
    });
    Interpolated { samples, used }
}

fn made(source: &Grid, map: &Grid, wide: &Grid, (x, y): (isize, isize), numbers: &Numbers) -> Made {
    let (none, straight, shift) = (numbers.none, numbers.straight, numbers.shift);
    let above = |right: isize| source.at(x + right, y);
    let below = |right: isize| source.at(x + right, y + 1);
    let plain = mean_above_below(source, x, y);
    let plain_with = |direction| Made {
        sample: plain,
        direction,
    };
    let here = wide.at(x, y);
    if here == none {
        return plain_with(none);
    }
    let limit = numbers.limit(here);
    let is_far = |right| (here - wide.at(x + right, y)).abs() > limit;
    if is_far(-1) && is_far(1) {
        return plain_with(straight);
    }
    if limit < 9 << shift {
        let near = [-1, 0, 1].map(|right| [above(right), below(right)]);
        let near = near.as_flattened();
        let sum: i32 = near.iter().map(|sample| sample >> shift).sum();
        let squares: i32 = near.iter().map(|sample| (sample >> shift).pow(2)).sum();
        if 6 * squares - sum * sum < 576 {
            return plain_with(none);
        }
    }
    if x > 1 && x < wide.width as isize - 2 {
        let step = 3 << shift;
        // A thin line that goes straight up, dark or bright.
        let is_dark = |row: &dyn Fn(isize) -> i32| {
            row(0) < row(-2).max(row(-1)) - step && row(0) < row(2).max(row(1)) - step
        };
        let is_bright = |row: &dyn Fn(isize) -> i32| {
            row(0) > row(-2).min(row(-1)) + step && row(0) > row(2).min(row(1)) + step
        };
        if (is_dark(&above) && is_dark(&below)) || (is_bright(&above) && is_bright(&below)) {
            return plain_with(straight);
        }
    }

    // How much three samples above and below differ along a direction.
    let difference = |right: isize| -> i32 {
        [-1, 0, 1]
            .map(|at| (above(at) - below(at - right)).abs() + (below(at) - above(at + right)).abs())
            .iter()
            .sum()
    };
    // The two samples above and the two below that a direction leads to.
    let halves = |right: isize| {
        let (near, far) = (right / 2, (right + 1) / 2);
        (above(near) + above(far), below(-near) + below(-far))
    };
    let right_room = wide.width as isize - 2 - x;
    let direction = (here - straight + (1 << (1 + shift))) >> (2 + shift);
    // As far to both sides as the picture goes.
    let held = |right: isize| {
        if right < 0 {
            right.max(1 - x).max(-right_room)
        } else {
            right.min(x - 1).min(right_room)
        }
    };
    let mut best: Option<(isize, i32)> = None;
    let mut least = numbers.noise * 8;
    for right in held(direction as isize - 2)..=held(direction as isize + 2) {
        let found = difference(right);
        if found < least && fits(source, map, (x, y), (here, limit), right, numbers) {
            let (upper, lower) = halves(right);
            best = Some((right, (upper + lower + 2) / 4));
            least = found;
        }
    }
    if best.is_none() {
        let (one, other) = (above(0), below(0));
        let allowed = one.min(other)..=one.max(other);
        let near = numbers.near as isize;
        least = numbers.noise * 7;
        for right in (1 - x).max(-near)..=right_room.min(near) {
            let (upper, lower) = halves(right);
            let sample = (upper + lower + 2) / 4;
            let found = difference(right) + (upper - lower).abs();
            if found < least && allowed.contains(&sample) {
                best = Some((right, sample));
                least = found;
            }
        }
    }
    best.map_or_else(
        || plain_with(straight),
        |(right, sample)| Made {
            sample,
            direction: straight + ((right as i32) << (2 + shift)),
        },
    )
}

/// Whether the rows above and below have this direction where it leads, and halfway.
fn fits(
    source: &Grid,
    map: &Grid,
    (x, y): (isize, isize),
    (here, limit): (i32, i32),
    right: isize,
    numbers: &Numbers,
) -> bool {
    let above = |right: isize| map.at(x + right, y);
    let below = |right: isize| map.at(x + right, y + 1);
    let is_like = |one: i32, other: i32| (one - other).abs() <= limit;
    let is_there = |found: i32| found != numbers.none && is_like(found, here);
    let ends = [-1, 0, 1];
    if !ends.iter().any(|at| is_there(above(at + right)))
        || !ends.iter().any(|at| is_there(below(at - right)))
    {
        return false;
    }
    let (near, far) = (right / 2, (right + 1) / 2);
    let halfway: i32 = ends
        .map(|at| (source.at(x + near + at, y) - source.at(x - near + at, y + 1)).abs())
        .iter()
        .sum();
    if halfway >= numbers.noise * 4 {
        return false;
    }
    let upper = [above(near), above(far)];
    let lower = [below(-near), below(-far)];
    let agree = upper
        .iter()
        .any(|&one| one != numbers.none && lower.iter().any(|&other| is_like(one, other)));
    agree
        && upper.iter().any(|&found| is_like(here, found))
        && lower.iter().any(|&found| is_like(here, found))
}

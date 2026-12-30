//! Finding corners and junctions, where one direction cannot be right.

use super::grid::Grid;
use super::numbers::Numbers;

/// Half a blur, from the middle outwards. The whole has a sum of 65536.
pub(crate) const BLUR: [i32; 4] = [26_152, 15_862, 3539, 291];
pub(crate) const WIDE_BLUR: [i32; 5] = [18_508, 14_415, 6809, 1951, 339];

/// Corners are at least as far from the edges of the picture.
pub(crate) const MARGIN: (isize, isize) = (4, 3);

/// How much the picture changes across and along, squared, and the product of both. Blurred.
pub(crate) struct Slopes {
    across: Grid,
    along: Grid,
    both: Grid,
}

fn blurred(grid: &Grid, half: &[i32]) -> Grid {
    let one_way = |grid: &Grid, (right, down): (isize, isize)| {
        Grid::made(grid.width, grid.height, |x, y| {
            let mut sum = i64::from(grid.at(x, y)) * i64::from(half[0]);
            for (distance, &weight) in (1..).zip(&half[1..]) {
                let mut before = (x - right * distance, y - down * distance);
                let mut after = (x + right * distance, y + down * distance);
                // Beyond the edges the sample on the other side counts twice.
                if !grid.contains(before.0, before.1) {
                    before = after;
                } else if !grid.contains(after.0, after.1) {
                    after = before;
                }
                let pair = grid.at(before.0, before.1) + grid.at(after.0, after.1);
                sum += i64::from(pair) * i64::from(weight);
            }
            ((sum + 32_768) / 65_536) as i32
        })
    };
    one_way(&one_way(grid, (1, 0)), (0, 1))
}

pub(crate) fn slopes(source: &Grid, numbers: &Numbers) -> Slopes {
    let smooth = blurred(source, &BLUR);
    let picture = |make: fn(i32, i32) -> i32| {
        let products = Grid::made(source.width, source.height, |x, y| {
            let across = (smooth.at(x + 1, y) - smooth.at(x - 1, y)) >> numbers.shift;
            let along = (smooth.at(x, y - 1) - smooth.at(x, y + 1)) >> numbers.shift;
            make(across, along) / 2
        });
        blurred(&products, &WIDE_BLUR)
    };
    Slopes {
        across: picture(|across, _| across * across),
        along: picture(|_, along| along * along),
        both: picture(|across, along| across * along),
    }
}

/// Whether there is a corner above or below a gap. `used` is the map of directions used.
pub(crate) fn is_corner(
    slopes: &Slopes,
    used: &Grid,
    x: isize,
    y: isize,
    numbers: &Numbers,
) -> bool {
    let direction = used.at(x, y);
    let (width, height) = (used.width as isize, used.height as isize);
    let is_inside =
        (MARGIN.0..width - MARGIN.0).contains(&x) && (MARGIN.1..height - MARGIN.1).contains(&y);
    if !is_inside || direction == numbers.none || direction == numbers.straight {
        return false;
    }
    [y, y + 1].into_iter().any(|y| {
        let [across, along, both] =
            [&slopes.across, &slopes.along, &slopes.both].map(|grid| i64::from(grid.at(x, y)));
        let sum = across + along;
        100 * (across * along - both * both) - 9 * sum * sum >= 77_600
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As in the original, where the second sample of a row takes the fourth one twice.
    #[test]
    fn samples_near_the_edges_count_twice() {
        let row = |bright: isize| Grid::made(9, 1, |x, _| if x == bright { 65_536 } else { 0 });
        let left = blurred(&row(3), &BLUR);
        assert_eq!(left.numbers()[..4], [582, 7078, 15_862, 26_152]);
        let right = blurred(&row(5), &BLUR);
        assert_eq!(right.numbers()[5..], [26_152, 15_862, 7078, 582]);
    }
}

//! Making directions agree with those around them.

use super::grid::AROUND;
use super::grid::Grid;
use super::numbers::Near;
use super::numbers::Numbers;

/// Where the edges are for a map.
pub(crate) enum Edges<'edges> {
    /// The map has the same rows.
    Rows(&'edges Grid),
    /// Each row of the map is between two rows of this.
    Gaps(&'edges Grid),
}

impl Edges<'_> {
    /// Whether the map can have a direction here.
    fn has(&self, x: isize, y: isize) -> bool {
        match self {
            Self::Rows(edges) => {
                edges.has_columns_beside(x) && edges.has_rows_beside(y) && edges.at(x, y) == 1
            }
            Self::Gaps(edges) => is_between(edges, x, y),
        }
    }
}

/// Whether a gap between rows has an edge above or below.
pub(crate) fn is_between(edges: &Grid, x: isize, y: isize) -> bool {
    edges.has_columns_beside(x) && (edges.at(x, y) == 1 || edges.at(x, y + 1) == 1)
}

fn direction(map: &Grid, x: isize, y: isize, numbers: &Numbers) -> Option<i32> {
    let is_inside = (0..map.height as isize).contains(&y);
    let found = is_inside.then(|| map.at(x, y));
    found.filter(|&found| found != numbers.none)
}

fn near(map: &Grid, x: isize, y: isize, numbers: &Numbers) -> Near {
    Near::new(AROUND.map(|(right, down)| direction(map, x + right, y + down, numbers)))
}

/// Replaces each direction by the mean of those around that are like the middle one, and
/// removes it if they are few.
pub(crate) fn filtered(map: &Grid, edges: &Edges<'_>, numbers: &Numbers) -> Grid {
    Grid::made(map.width, map.height, |x, y| {
        let here = map.at(x, y);
        if !edges.has(x, y) {
            return here;
        }
        let near = near(map, x, y, numbers);
        if near.count() < 4 {
            return numbers.none;
        }
        let middle = near.middle();
        let alike = near.alike(middle, numbers.limit(middle));
        if alike.count < 4 || (alike.count < 5 && here == numbers.none) {
            return numbers.none;
        }
        alike.mean_with(middle)
    })
}

/// Gives edges without a direction that of most around them.
pub(crate) fn expanded(map: &Grid, edges: &Edges<'_>, numbers: &Numbers) -> Grid {
    Grid::made(map.width, map.height, |x, y| {
        let here = map.at(x, y);
        if here != numbers.none || !edges.has(x, y) {
            return here;
        }
        let near = near(map, x, y, numbers);
        if near.count() < 5 {
            return here;
        }
        let middle = near.middle();
        let alike = near.alike(middle, numbers.limit(middle));
        if alike.count < 5 {
            return here;
        }
        alike.mean_with(middle)
    })
}

/// A map for the gaps between rows, from the directions above and below.
pub(crate) fn carried_over(map: &Grid, edges: &Grid, numbers: &Numbers) -> Grid {
    Grid::made(map.width, map.height - 1, |x, y| {
        let none = numbers.none;
        if !is_between(edges, x, y) {
            return none;
        }
        let row = |y| [-1, 0, 1].map(|right| map.at(x + right, y));
        let (above, below) = (row(y), row(y + 1));
        let all = above.into_iter().chain(below);
        let near = Near::new(all.map(|found| Some(found).filter(|&found| found != none)));
        if near.count() < 3 {
            return none;
        }
        let middle = near.middle();
        let limit = numbers.limit(middle);
        let fits = |one: i32, other: i32| (one - other).abs() <= limit;
        // The original compares the last one above with the first one below, too.
        let pairs = [(0, 0), (1, 1), (2, 0)].into_iter().enumerate();
        let fitting = pairs.filter(|&(at, (one, other))| {
            fits(above[one], below[other]) || above[at] == none || below[at] == none
        });
        let alike = near.alike(middle, limit);
        if fitting.count() < 2 || alike.count < 2 || alike.count + 2 < near.count() {
            return none;
        }
        alike.mean_with(middle)
    })
}

/// Whether a direction that was used no longer is what it was, once it is tidied.
pub(crate) fn has_changed(used: i32, tidy: i32, numbers: &Numbers) -> bool {
    used != numbers.none && used != numbers.straight && (tidy - used).abs() > numbers.limit(tidy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Eedi2Settings;

    /// Two each go left, straight up and right. Those above fit those below.
    #[test]
    fn directions_that_disagree_are_not_carried_over() {
        let numbers = Numbers::new(&Eedi2Settings::default(), 255, false);
        let edges = Grid::made(3, 2, |_, _| 1);
        let carried_over = |outer: i32| {
            let map = Grid::made(3, 2, |x, _| [128 - outer, 128, 128 + outer][x as usize]);
            carried_over(&map, &edges, &numbers).at(1, 0)
        };
        assert_eq!(carried_over(4), 128);
        assert_eq!(carried_over(32), numbers.none);
    }
}

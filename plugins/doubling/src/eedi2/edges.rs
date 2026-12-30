//! Finding edges. In these pictures an edge is 1, and all else 0.

use super::grid::AROUND;
use super::grid::Grid;
use super::numbers::Numbers;

pub(crate) fn found(source: &Grid, numbers: &Numbers) -> Grid {
    let first = picture(source, |x, y| is_edge(source, x, y, numbers));
    let eroded = eroded(&first, numbers);
    let dilated = picture(&eroded, |x, y| {
        eroded.at(x, y) == 1 || count(&eroded, x, y) >= numbers.dilate_from
    });
    joined(&self::eroded(&dilated, numbers))
}

/// Nothing in the first and last row and column is an edge.
fn picture(like: &Grid, is_edge: impl Fn(isize, isize) -> bool) -> Grid {
    Grid::made(like.width, like.height, |x, y| {
        let is_inside = like.has_columns_beside(x) && like.has_rows_beside(y);
        i32::from(is_inside && is_edge(x, y))
    })
}

fn is_edge(source: &Grid, x: isize, y: isize, numbers: &Numbers) -> bool {
    let shift = numbers.shift;
    let is_flat = |x| {
        let [above, here, below] = [-1, 0, 1].map(|row| source.at(x, y + row));
        let limit = 10 << shift;
        (above - here).abs() < limit
            && (here - below).abs() < limit
            && (above - below).abs() < limit
    };
    if is_flat(x) || (is_flat(x - 1) && is_flat(x + 1)) {
        return false;
    }
    let near = AROUND.map(|(right, down)| source.at(x + right, y + down));
    let sum: i32 = near.iter().map(|sample| sample >> shift).sum();
    let squares: i32 = near.iter().map(|sample| (sample >> shift).pow(2)).sum();
    if 9 * squares - sum * sum < numbers.variance {
        return false;
    }
    let [_, above, _, left, here, right, _, below, _] = near;
    let across = (right - left).abs() >> shift;
    let along = (above - below)
        .abs()
        .max((above - here).abs())
        .max((here - below).abs())
        >> shift;
    let bend = |one: i32, other: i32| (one - 2 * here + other).abs() >> shift;
    across * across + along * along >= numbers.steepness
        || bend(left, right) + bend(above, below) >= numbers.line_contrast
}

/// How many of the eight around are edges.
fn count(edges: &Grid, x: isize, y: isize) -> i32 {
    let all = AROUND.map(|(right, down)| edges.at(x + right, y + down));
    all.iter().sum::<i32>() - edges.at(x, y)
}

fn eroded(edges: &Grid, numbers: &Numbers) -> Grid {
    picture(edges, |x, y| {
        edges.at(x, y) == 1 && count(edges, x, y) >= numbers.erode_below
    })
}

/// Fills short gaps in rows of edges, and removes edges that are alone in theirs.
fn joined(edges: &Grid) -> Grid {
    picture(edges, |x, y| {
        let is_near_the_side = x < 3 || x + 3 >= edges.width as isize;
        let is_edge = |right| edges.at(x + right, y) == 1;
        if is_near_the_side {
            is_edge(0)
        } else if is_edge(0) {
            [-3, -2, -1, 1, 2, 3].into_iter().any(is_edge)
        } else {
            (is_edge(1) && (is_edge(-1) || is_edge(-2) || is_edge(-3)))
                || (is_edge(2) && (is_edge(-1) || is_edge(-2)))
                || (is_edge(3) && is_edge(-1))
        }
    })
}

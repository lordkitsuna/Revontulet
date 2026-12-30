//! Rows around a row of a frame, and whether they are combed.

/// The row `distance` further, which can be negative. Beyond the edges it is the one on
/// the other side, and if there is none either, the row itself.
pub(crate) fn mirrored(row: usize, distance: isize, height: usize) -> usize {
    let on = |distance| {
        row.checked_add_signed(distance)
            .filter(|&found| found < height)
    };
    on(distance).or_else(|| on(-distance)).unwrap_or(row)
}

/// Whether the middle one of five rows stands out from those above and below by more than
/// `limit`, and from the shape of all of them.
pub(crate) fn is_combed([far_above, above, own, below, far_below]: [i32; 5], limit: i32) -> bool {
    let (over, under) = (own - above, own - below);
    let stands_out = (over > limit && under > limit) || (over < -limit && under < -limit);
    stands_out && (far_above + 4 * own + far_below - 3 * (above + below)).abs() > 6 * limit
}

/// WGSL for both.
pub(crate) const TEXT: &str = "
fn mirrored(row: i32, distance: i32, height: i32) -> i32 {
    let found = row + distance;
    if found >= 0 && found < height { return found; }
    let other = row - distance;
    return select(row, other, other >= 0 && other < height);
}
fn is_combed(far: i32, above: i32, own: i32, below: i32, limit: i32) -> bool {
    let over = own - above;
    let under = own - below;
    return ((over > limit && under > limit) || (over < -limit && under < -limit))
        && abs(far + 4 * own - 3 * (above + below)) > 6 * limit;
}
";

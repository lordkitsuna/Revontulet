//! The rows around the one that a deinterlacer makes, on the CPU.

use crate::number::Exact;

/// The planes that a deinterlacer reads, as rows.
pub(crate) struct Planes<'frames, T> {
    /// The frame before.
    pub before: Vec<&'frames [T]>,
    pub current: Vec<&'frames [T]>,
    /// The frame after.
    pub after: Vec<&'frames [T]>,
    /// The frame with the last field before this moment that has the missing rows.
    pub earlier: Vec<&'frames [T]>,
    /// The frame with the first field after this moment that has them.
    pub later: Vec<&'frames [T]>,
    pub guide: Option<Vec<&'frames [T]>>,
}

/// The rows around one missing row.
pub(crate) struct Nearby<'frames, T> {
    /// The rows above and below. At the edges one takes the place of both.
    pub before: [&'frames [T]; 2],
    pub current: [&'frames [T]; 2],
    pub after: [&'frames [T]; 2],
    /// The rows 3 above and 3 below.
    pub current_far: [&'frames [T]; 2],
    pub earlier: SameField<'frames, T>,
    pub later: SameField<'frames, T>,
    pub guide: Option<&'frames [T]>,
}

/// Rows of the field that has the missing row.
pub(crate) struct SameField<'frames, T> {
    pub here: &'frames [T],
    /// The rows 2 above and 2 below.
    pub near: [&'frames [T]; 2],
    /// The rows 4 above and 4 below.
    pub far: [&'frames [T]; 2],
}

impl<'frames, T> Planes<'frames, T> {
    /// The rows around row `y`.
    pub(crate) fn around(&self, y: usize) -> Nearby<'frames, T> {
        let up = if y > 0 { -1 } else { 1 };
        let down = if y + 1 < self.current.len() { 1 } else { -1 };
        let pair = |rows: &Vec<&'frames [T]>, distance: isize| {
            [up, down].map(|way: isize| {
                let row = y.saturating_add_signed(way * distance);
                rows[row.min(rows.len() - 1)]
            })
        };
        let same_field = |rows: &Vec<&'frames [T]>| SameField {
            here: rows[y],
            near: pair(rows, 2),
            far: pair(rows, 4),
        };
        Nearby {
            before: pair(&self.before, 1),
            current: pair(&self.current, 1),
            after: pair(&self.after, 1),
            current_far: pair(&self.current, 3),
            earlier: same_field(&self.earlier),
            later: same_field(&self.later),
            guide: self.guide.as_ref().map(|rows| rows[y]),
        }
    }
}

/// The two samples of a pair of rows in column `x`, as numbers.
pub(crate) fn at<T: Exact>(rows: [&[T]; 2], x: usize) -> [T::Number; 2] {
    rows.map(|row| row[x].number())
}

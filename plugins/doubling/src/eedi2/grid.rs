//! A picture of whole numbers.

use revontulet_api::Sample;

#[derive(Clone)]
pub(crate) struct Grid {
    pub width: usize,
    pub height: usize,
    numbers: Vec<i32>,
}

impl Grid {
    /// Samples above `most`, which should not be there, count as `most`.
    pub(crate) fn read<T: Sample + Into<i32>>(rows: &[&[T]], most: i32) -> Self {
        let numbers = rows.iter().flat_map(|row| row.iter());
        Self {
            width: rows[0].len(),
            height: rows.len(),
            numbers: numbers.map(|&sample| sample.into().min(most)).collect(),
        }
    }

    /// `make` gets the column and the row.
    pub(crate) fn made(
        width: usize,
        height: usize,
        mut make: impl FnMut(isize, isize) -> i32,
    ) -> Self {
        let mut numbers = Vec::with_capacity(width * height);
        for y in 0..height as isize {
            numbers.extend((0..width as isize).map(|x| make(x, y)));
        }
        Self {
            width,
            height,
            numbers,
        }
    }

    /// Row by row.
    pub(crate) fn numbers(&self) -> &[i32] {
        &self.numbers
    }

    /// Beyond the edges the last number repeats.
    #[inline]
    pub(crate) fn at(&self, x: isize, y: isize) -> i32 {
        let x = x.clamp(0, self.width as isize - 1) as usize;
        let y = y.clamp(0, self.height as isize - 1) as usize;
        self.numbers[y * self.width + x]
    }

    /// The numbers of a row around a column, which is in the middle.
    pub(crate) fn row_around<const COUNT: usize>(&self, x: isize, y: isize) -> [i32; COUNT] {
        let first = x - COUNT as isize / 2;
        let row = y.clamp(0, self.height as isize - 1) as usize * self.width;
        let is_inside = first >= 0 && first as usize + COUNT <= self.width;
        if is_inside {
            let numbers = &self.numbers[row + first as usize..][..COUNT];
            return numbers.try_into().expect("it has as many");
        }
        std::array::from_fn(|at| self.at(first + at as isize, y))
    }

    pub(crate) fn contains(&self, x: isize, y: isize) -> bool {
        (0..self.width as isize).contains(&x) && (0..self.height as isize).contains(&y)
    }

    /// Whether this is not one of the first and last columns.
    #[inline]
    pub(crate) fn has_columns_beside(&self, x: isize) -> bool {
        x >= 1 && x + 1 < self.width as isize
    }

    #[inline]
    pub(crate) fn has_rows_beside(&self, y: isize) -> bool {
        y >= 1 && y + 1 < self.height as isize
    }
}

/// The nine places around a place, itself included.
pub(crate) const AROUND: [(isize, isize); 9] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (-1, 0),
    (0, 0),
    (1, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
];

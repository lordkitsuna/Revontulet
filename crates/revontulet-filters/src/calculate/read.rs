//! Which sample a formula reads.

use super::formula::Formula;
use super::operation::Operation;

/// Farther than this is beyond the edge of any picture. Sums with it always fit.
/// `NEAREST` in `operation.rs` has the same number.
pub(super) const FARTHEST: i32 = 1 << 24;

/// A sample that a [`Formula`](crate::Formula) reads, seen from the one that is made.
///
/// ```
/// use revontulet_filters::Formula;
/// use revontulet_filters::SampleRead;
///
/// // How much the first clip changed since the frame before.
/// let before = SampleRead::clip(0).later(-1);
/// let change = (Formula::clip(0) - before).abs();
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SampleRead {
    pub(super) source: Source,
    pub(super) right: i32,
    pub(super) down: i32,
}

/// The plane that a sample is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Source {
    pub clip: usize,
    /// How many frames later than the one that is made.
    pub later: isize,
    /// That which is made if `None`.
    pub plane: Option<usize>,
}

impl SampleRead {
    /// The sample at the same place of a clip. 0 is the one that `calculate` is called on, and
    /// the others follow.
    #[must_use]
    pub fn clip(number: usize) -> Self {
        Self {
            source: Source {
                clip: number,
                later: 0,
                plane: None,
            },
            right: 0,
            down: 0,
        }
    }

    /// So many columns to the right and rows down, or to the left and up if negative. Beyond
    /// the edges the last sample repeats.
    #[must_use]
    pub fn shifted(self, right: i32, down: i32) -> Self {
        Self {
            right: right.clamp(-FARTHEST, FARTHEST),
            down: down.clamp(-FARTHEST, FARTHEST),
            ..self
        }
    }

    /// The sample in this column and row, both from 0, wherever the one is that is made. The
    /// nearest one counts, or the even one of two, and beyond the edges the last sample repeats.
    /// If this is [`shifted`](Self::shifted), that comes on top.
    ///
    /// ```
    /// use revontulet_filters::Formula;
    /// use revontulet_filters::SampleRead;
    ///
    /// // Waves that move the picture to the left and right.
    /// let moved = Formula::column() + (Formula::row() / 20.0).sin() * 8.0;
    /// let waves = SampleRead::clip(0).at(moved, Formula::row());
    /// ```
    ///
    /// A place very near the middle between two samples can become one of them on the CPU and the
    /// other on the GPU, if `sin`, a division or the like made it.
    ///
    /// Frames that are interlaced are refused, unless the row is plainly [`Formula::row`].
    #[must_use]
    pub fn at(self, column: impl Into<Formula>, row: impl Into<Formula>) -> Formula {
        Formula::new(Operation::ReadAt(self), vec![column.into(), row.into()])
    }

    /// So many frames later, or earlier if negative. If there is none, the current frame takes
    /// its place.
    #[must_use]
    pub fn later(mut self, frames: isize) -> Self {
        self.source.later = frames;
        self
    }

    /// A weighted sum of the samples around it, as for sharpening or finding edges. The middle
    /// weight is that of the sample itself. Divide by the sum of the weights to keep the
    /// brightness:
    ///
    /// ```
    /// use revontulet_filters::SampleRead;
    ///
    /// let soft = SampleRead::clip(0).weighted([[1.0, 2.0, 1.0]; 3]) / 12.0;
    /// ```
    ///
    /// With an even number of weights, there is one more to the left, or above. Rows can be lists
    /// too, if their length is only known when a program runs. Each has its own middle.
    #[must_use]
    pub fn weighted<Row: AsRef<[f32]>>(self, weights: impl AsRef<[Row]>) -> Formula {
        let weights = weights.as_ref();
        let mut parts = Vec::new();
        for (down, row) in weights.iter().enumerate() {
            let row = row.as_ref();
            for (right, &weight) in row.iter().enumerate() {
                if weight == 0.0 {
                    continue;
                }
                let read = Self {
                    right: moved(self.right, right, row.len()),
                    down: moved(self.down, down, weights.len()),
                    ..self
                };
                parts.push(Formula::from(read) * weight);
            }
        }
        // In pairs, as one long chain would be too deep for a formula.
        while parts.len() > 1 {
            let mut pairs = parts.into_iter();
            let mut sums = Vec::with_capacity(pairs.len().div_ceil(2));
            while let Some(first) = pairs.next() {
                sums.push(match pairs.next() {
                    Some(second) => first + second,
                    None => first,
                });
            }
            parts = sums;
        }
        parts.pop().unwrap_or_else(|| Formula::from(0.0))
    }

    /// From this plane, instead of the one that is made. Both need the same size.
    #[must_use]
    pub fn plane(mut self, plane: usize) -> Self {
        self.source.plane = Some(plane);
        self
    }
}

/// The place of weight `number` of `count`, the middle one being at `from`.
fn moved(from: i32, number: usize, count: usize) -> i32 {
    let moved = i64::from(from) + number as i64 - (count / 2) as i64;
    moved.clamp(i64::from(-FARTHEST), i64::from(FARTHEST)) as i32
}

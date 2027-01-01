//! Formulas as users write them.

use std::fmt;
use std::ops::Add;
use std::ops::Div;
use std::ops::Mul;
use std::ops::Neg;
use std::ops::Rem;
use std::ops::Sub;
use std::sync::Arc;

use super::operation::One;
use super::operation::Operation;
use super::operation::Two;
use super::read::SampleRead;

/// Longer chains of operations are refused, as they are followed and dropped one level at a
/// time.
const MAX_DEPTH: usize = 1000;

/// Powers up to this are multiplications.
const MOST_FACTORS: f32 = 8.0;

/// How to make a sample from others, for [`calculate`](crate::FiltersExt::calculate).
///
/// Formulas are written with `+`, `-`, `*`, `/`, `%` and the methods here, from samples and plain
/// numbers:
///
/// ```
/// use revontulet_api::Clip;
/// use revontulet_api::Result;
/// use revontulet_filters::FiltersExt;
/// use revontulet_filters::Formula;
/// use revontulet_filters::PlaneFormulas;
///
/// /// White where two clips differ by 10 or more, and darker where they differ less.
/// fn difference(one: Clip, other: Clip) -> Result<Clip> {
///     let difference = (Formula::clip(0) - Formula::clip(1)).abs();
///     one.calculate([other], &PlaneFormulas::all(difference * 25.5))
/// }
/// ```
///
/// Samples are numbers from 0 to 255, whatever format the clip has. Those of 10 bits go up to
/// 255.75 in steps of a quarter, and so on, so a formula means the same for all whole numbers.
/// The colours U and V are around 128, also for floats.
///
/// Floats do not have the limited range of most video: their black is always 0 and their white
/// 255, while whole numbers have 16 and 235 there. `convert` the clips to one format first if a
/// formula reads both, or if it has such levels in it and has to work for both.
///
/// Something divided by 0 is 0. What `%` leaves has the sign of the number on the left, and is
/// also 0 for 0.
#[derive(Clone)]
pub struct Formula {
    pub(super) node: Arc<Node>,
}

pub(super) struct Node {
    pub operation: Operation,
    pub parts: Vec<Formula>,
    depth: usize,
}

/// A formula for each plane, for [`calculate`](crate::FiltersExt::calculate).
#[derive(Clone, Debug, Default)]
pub struct PlaneFormulas {
    pub(super) planes: [Option<Formula>; 3],
}

impl fmt::Debug for Formula {
    /// Only what it does last. All of it can be endless, as parts can be used many times.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = formatter.debug_struct("Formula");
        shown.field("last", &self.node.operation);
        shown.field("depth", &self.node.depth);
        shown.finish()
    }
}

impl PlaneFormulas {
    /// One for each plane, in their order. `None` leaves a plane as it is. Those that a clip
    /// does not have are not used.
    #[must_use]
    pub fn new(planes: [Option<Formula>; 3]) -> Self {
        Self { planes }
    }

    /// The same formula for all planes.
    #[must_use]
    pub fn all(formula: impl Into<Formula>) -> Self {
        let formula = formula.into();
        Self {
            planes: [(); 3].map(|()| Some(formula.clone())),
        }
    }

    /// A formula for the first plane, which holds the brightness unless the clip is RGB. The
    /// others stay as they are.
    #[must_use]
    pub fn first(formula: impl Into<Formula>) -> Self {
        Self {
            planes: [Some(formula.into()), None, None],
        }
    }
}

impl Formula {
    pub(super) fn new(operation: Operation, parts: Vec<Self>) -> Self {
        let depth = parts.iter().map(|part| part.node.depth + 1).max();
        let depth = depth.unwrap_or(0);
        if depth > MAX_DEPTH {
            return Self::new(Operation::TooLong, Vec::new());
        }
        Self {
            node: Arc::new(Node {
                operation,
                parts,
                depth,
            }),
        }
    }

    fn one(&self, operation: One) -> Self {
        Self::new(Operation::One(operation), vec![self.clone()])
    }

    pub(super) fn two(&self, operation: Two, other: impl Into<Self>) -> Self {
        Self::new(Operation::Two(operation), vec![self.clone(), other.into()])
    }

    /// The sample at the same place of a clip: [`SampleRead::clip`]. [`SampleRead`] has those around it.
    #[must_use]
    pub fn clip(number: usize) -> Self {
        SampleRead::clip(number).into()
    }

    /// The column of the sample that is made, from 0 at the left. In U and V of 4:2:0 there are
    /// half as many.
    #[must_use]
    pub fn column() -> Self {
        Self::new(Operation::Column, Vec::new())
    }

    /// Its row, from 0 at the top.
    #[must_use]
    pub fn row() -> Self {
        Self::new(Operation::Row, Vec::new())
    }

    /// How many columns the plane has.
    #[must_use]
    pub fn width() -> Self {
        Self::new(Operation::Width, Vec::new())
    }

    /// How many rows the plane has.
    #[must_use]
    pub fn height() -> Self {
        Self::new(Operation::Height, Vec::new())
    }

    /// The number of the frame that is made, from 0.
    #[must_use]
    pub fn frame() -> Self {
        Self::new(Operation::Frame, Vec::new())
    }

    /// Without its sign.
    #[must_use]
    pub fn abs(&self) -> Self {
        self.one(One::Absolute)
    }

    /// The square root, or 0 for negative numbers.
    #[must_use]
    pub fn sqrt(&self) -> Self {
        self.one(One::Root)
    }

    /// e to the power of it. The same as for 88 if it is larger.
    #[must_use]
    pub fn exp(&self) -> Self {
        self.one(One::Exponential)
    }

    /// The natural logarithm. Numbers below 1.2e-38, also negative ones, count as that.
    #[must_use]
    pub fn ln(&self) -> Self {
        self.one(One::Logarithm)
    }

    /// The sine of an angle in radians. The GPU is only exact for a few turns.
    #[must_use]
    pub fn sin(&self) -> Self {
        self.one(One::Sine)
    }

    /// The cosine of an angle in radians. The GPU is only exact for a few turns.
    #[must_use]
    pub fn cos(&self) -> Self {
        self.one(One::Cosine)
    }

    /// The next whole number that is not above it.
    #[must_use]
    pub fn floor(&self) -> Self {
        self.one(One::Floor)
    }

    /// The nearest whole number, and the even one of two.
    #[must_use]
    pub fn round(&self) -> Self {
        self.one(One::Round)
    }

    /// Without its digits after the point: the next whole number towards 0.
    #[must_use]
    pub fn trunc(&self) -> Self {
        self.one(One::Truncate)
    }

    /// Formulas ordered by what they give for each sample, the smallest first. The one in the
    /// middle is the median:
    ///
    /// ```
    /// use revontulet_filters::Formula;
    /// use revontulet_filters::SampleRead;
    ///
    /// let read = |right| SampleRead::clip(0).shifted(right, 0);
    /// let [_, median, _] = Formula::sorted([read(-1), read(0), read(1)]);
    /// ```
    ///
    /// Each takes more operations the more there are: 25 formulas take about 280.
    /// [`sorted_list`](Self::sorted_list) takes as many as a program only knows when it runs.
    #[must_use]
    pub fn sorted<const COUNT: usize>(formulas: [impl Into<Self>; COUNT]) -> [Self; COUNT] {
        let mut sorted = formulas.map(Into::into);
        sort(&mut sorted);
        sorted
    }

    /// Does what [`sorted`](Self::sorted) does with any number of formulas.
    ///
    /// ```
    /// use revontulet_filters::Formula;
    /// use revontulet_filters::SampleRead;
    ///
    /// fn median_of_row(radius: i32) -> Option<Formula> {
    ///     let around = (-radius..=radius).map(|right| SampleRead::clip(0).shifted(right, 0));
    ///     let mut sorted = Formula::sorted_list(around);
    ///     let middle = sorted.len() / 2;
    ///     (!sorted.is_empty()).then(|| sorted.swap_remove(middle))
    /// }
    /// ```
    #[must_use]
    pub fn sorted_list(formulas: impl IntoIterator<Item = impl Into<Self>>) -> Vec<Self> {
        let mut sorted: Vec<Self> = formulas.into_iter().map(Into::into).collect();
        sort(&mut sorted);
        sorted
    }

    /// The smaller one.
    #[must_use]
    pub fn min(&self, other: impl Into<Self>) -> Self {
        self.two(Two::Least, other)
    }

    /// The larger one.
    #[must_use]
    pub fn max(&self, other: impl Into<Self>) -> Self {
        self.two(Two::Most, other)
    }

    /// Itself, but at least `least` and at most `most`. `most` counts if it is the smaller one.
    #[must_use]
    pub fn clamp(&self, least: impl Into<Self>, most: impl Into<Self>) -> Self {
        self.max(least).min(most)
    }

    /// To the power of another. If that is a plain whole number from 1 to 8, it is multiplied
    /// with itself, which is exact for small whole numbers and works for negative ones. All
    /// other powers are only close, 0 for 0 and negative numbers, and at most the exponential
    /// of 88.
    #[must_use]
    pub fn pow(&self, exponent: impl Into<Self>) -> Self {
        let exponent = exponent.into();
        if let Operation::Constant(bits) = exponent.node.operation {
            let number = f32::from_bits(bits);
            if (1.0..=MOST_FACTORS).contains(&number) && number.fract() == 0.0 {
                return self.multiplied(number as u32);
            }
        }
        self.two(Two::Power, exponent)
    }

    /// `count` times itself.
    fn multiplied(&self, count: u32) -> Self {
        if count == 1 {
            return self.clone();
        }
        let half = self.multiplied(count / 2);
        let even = &half * &half;
        if count.is_multiple_of(2) {
            even
        } else {
            even * self
        }
    }
}

impl From<f32> for Formula {
    /// The same number everywhere.
    fn from(number: f32) -> Self {
        Self::new(Operation::Constant(number.to_bits()), Vec::new())
    }
}

/// Batcher's odd-even mergesort: sorted parts of `size` are merged in pairs.
fn sort(formulas: &mut [Formula]) {
    let count = formulas.len();
    let mut size = 1;
    while size < count {
        let mut apart = size;
        while apart > 0 {
            for first in 0..count.saturating_sub(apart) {
                let second = first + apart;
                let is_compared = first >= apart % size
                    && (first - apart % size) % (2 * apart) < apart
                    && first / (2 * size) == second / (2 * size);
                if is_compared {
                    let less = formulas[first].min(&formulas[second]);
                    formulas[second] = formulas[first].max(&formulas[second]);
                    formulas[first] = less;
                }
            }
            apart /= 2;
        }
        size *= 2;
    }
}

impl From<SampleRead> for Formula {
    fn from(read: SampleRead) -> Self {
        Self::new(Operation::Read(read), Vec::new())
    }
}

impl From<&Formula> for Formula {
    fn from(formula: &Formula) -> Self {
        formula.clone()
    }
}

/// For what is on the left, and for a plain number there and this on the right.
macro_rules! operators {
    ($left:ty: $($name:ident, $function:ident, $operation:expr;)*) => {$(
        impl<T: Into<Formula>> $name<T> for $left {
            type Output = Formula;

            fn $function(self, other: T) -> Formula {
                Formula::from(self).two($operation, other)
            }
        }

        impl $name<$left> for f32 {
            type Output = Formula;

            fn $function(self, other: $left) -> Formula {
                Formula::from(self).two($operation, other)
            }
        }
    )*};
}

macro_rules! all_operators {
    ($($left:ty,)*) => {$(
        operators! {
            $left:
            Add, add, Two::Add;
            Sub, sub, Two::Subtract;
            Mul, mul, Two::Multiply;
            Div, div, Two::Divide;
            Rem, rem, Two::Remainder;
        }

        impl Neg for $left {
            type Output = Formula;

            fn neg(self) -> Formula {
                Formula::from(self).one(One::Negative)
            }
        }
    )*};
}

all_operators! { Formula, &Formula, SampleRead, }

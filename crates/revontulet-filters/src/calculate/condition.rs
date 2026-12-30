//! Conditions in formulas.

use std::ops::BitAnd;
use std::ops::BitOr;
use std::ops::Not;

use super::formula::Formula;
use super::operation::One;
use super::operation::Operation;
use super::operation::Two;

/// Something about a sample that is true or not. [`choose`](Self::choose) makes a number of it:
///
/// ```
/// use revontulet_filters::Formula;
///
/// // White above the middle, and black elsewhere.
/// let mask = Formula::clip(0).is_above(127.5).choose(255.0, 0.0);
/// ```
///
/// `&` and `|` put two together, and `!` is the opposite.
#[derive(Clone, Debug)]
pub struct Condition {
    /// 1 if it is true, and 0 if not.
    formula: Formula,
}

impl Condition {
    /// One number if it is true, and another if not.
    #[must_use]
    pub fn choose(&self, if_true: impl Into<Formula>, if_not: impl Into<Formula>) -> Formula {
        let parts = vec![self.formula.clone(), if_true.into(), if_not.into()];
        Formula::new(Operation::Choose, parts)
    }
}

macro_rules! operators {
    ($($left:ty,)*) => {$(
        /// Whether both are true.
        impl<T: Into<Condition>> BitAnd<T> for $left {
            type Output = Condition;

            fn bitand(self, other: T) -> Condition {
                self.formula.condition(Two::And, other.into().formula)
            }
        }

        /// Whether at least one is true.
        impl<T: Into<Condition>> BitOr<T> for $left {
            type Output = Condition;

            fn bitor(self, other: T) -> Condition {
                self.formula.condition(Two::Or, other.into().formula)
            }
        }

        /// Whether it is not true.
        impl Not for $left {
            type Output = Condition;

            fn not(self) -> Condition {
                Condition {
                    formula: Formula::new(Operation::One(One::Not), vec![self.formula.clone()]),
                }
            }
        }
    )*};
}

operators! { Condition, &Condition, }

impl From<&Condition> for Condition {
    fn from(condition: &Condition) -> Self {
        condition.clone()
    }
}

impl Formula {
    fn condition(&self, operation: Two, other: impl Into<Self>) -> Condition {
        Condition {
            formula: self.two(operation, other),
        }
    }

    /// Whether it is larger than another.
    #[must_use]
    pub fn is_above(&self, other: impl Into<Self>) -> Condition {
        self.condition(Two::Above, other)
    }

    /// Whether it is smaller than another.
    #[must_use]
    pub fn is_below(&self, other: impl Into<Self>) -> Condition {
        other.into().condition(Two::Above, self)
    }

    /// Whether it is as large as another, or larger.
    #[must_use]
    pub fn is_at_least(&self, other: impl Into<Self>) -> Condition {
        self.condition(Two::AtLeast, other)
    }

    /// Whether it is as large as another, or smaller.
    #[must_use]
    pub fn is_at_most(&self, other: impl Into<Self>) -> Condition {
        other.into().condition(Two::AtLeast, self)
    }

    /// Whether both are exactly the same.
    #[must_use]
    pub fn is_equal_to(&self, other: impl Into<Self>) -> Condition {
        self.condition(Two::Equal, other)
    }
}

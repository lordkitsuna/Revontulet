//! Exact fractions.

/// An exact fraction, used for times in seconds.
///
/// `==` compares the two fields, so 1/2 and 2/4 differ.
/// [`is_same_amount`](Self::is_same_amount) compares what they stand for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rational {
    /// The number above the line.
    pub numerator: i64,
    /// The number below the line.
    pub denominator: i64,
}

impl Rational {
    /// The fraction `numerator / denominator`, exactly as given.
    #[must_use]
    pub const fn new(numerator: i64, denominator: i64) -> Self {
        Self {
            numerator,
            denominator,
        }
    }

    /// Whether both are the same amount, as 1/2 and 2/4 are. Nothing is the same as a fraction
    /// whose denominator is zero.
    #[must_use]
    pub const fn is_same_amount(self, other: Self) -> bool {
        // Products of two 64-bit numbers always fit.
        let one = self.numerator as i128 * other.denominator as i128;
        let two = other.numerator as i128 * self.denominator as i128;
        self.denominator != 0 && other.denominator != 0 && one == two
    }

    /// The same amount in lowest terms with a positive denominator. `None` if
    /// the denominator is zero or the result does not fit.
    #[must_use]
    pub fn reduced(self) -> Option<Self> {
        if self.denominator == 0 {
            return None;
        }
        let mut divisor = self.numerator.unsigned_abs();
        let mut rest = self.denominator.unsigned_abs();
        while rest != 0 {
            (divisor, rest) = (rest, divisor % rest);
        }
        let divisor = i128::from(divisor) * i128::from(self.denominator.signum());
        Some(Self {
            numerator: i64::try_from(i128::from(self.numerator) / divisor).ok()?,
            denominator: i64::try_from(i128::from(self.denominator) / divisor).ok()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_compared_exactly() {
        let half = Rational::new(1, 2);
        for same in [Rational::new(2, 4), Rational::new(-3, -6)] {
            assert!(half.is_same_amount(same), "{same:?} is a half");
        }
        let large = Rational::new(i64::MAX, i64::MAX - 1);
        for (one, two) in [
            (half, Rational::new(-1, 2)),
            (large, Rational::new(i64::MAX - 1, i64::MAX - 2)),
            (Rational::new(1, 0), Rational::new(1, 0)),
            (Rational::new(0, 0), half),
        ] {
            assert!(!one.is_same_amount(two), "{one:?} is not {two:?}");
        }
    }

    #[test]
    fn reduces_to_lowest_terms() {
        for (given, expected) in [
            (Rational::new(2, 4), Some(Rational::new(1, 2))),
            (Rational::new(3, -6), Some(Rational::new(-1, 2))),
            (Rational::new(0, -5), Some(Rational::new(0, 1))),
            (Rational::new(1, 0), None),
            (Rational::new(i64::MIN, -1), None),
            (Rational::new(i64::MIN, i64::MIN), Some(Rational::new(1, 1))),
        ] {
            assert_eq!(given.reduced(), expected, "{given:?}");
        }
    }
}

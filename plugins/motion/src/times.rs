//! Calculating with times. What does not fit in the end is `None`.

use revontulet_api::Rational;

pub(crate) fn multiplied(one: Rational, other: Rational) -> Option<Rational> {
    let numerator = i128::from(one.numerator) * i128::from(other.numerator);
    fitted(
        numerator,
        i128::from(one.denominator) * i128::from(other.denominator),
    )
}

pub(crate) fn divided(one: Rational, other: Rational) -> Option<Rational> {
    let numerator = i128::from(one.numerator) * i128::from(other.denominator);
    fitted(
        numerator,
        i128::from(one.denominator) * i128::from(other.numerator),
    )
}

pub(crate) fn sum(one: Rational, other: Rational) -> Option<Rational> {
    let [left, right, denominator] = shared(one, other);
    fitted(left.checked_add(right)?, denominator)
}

pub(crate) fn difference(one: Rational, other: Rational) -> Option<Rational> {
    let [left, right, denominator] = shared(one, other);
    fitted(left.checked_sub(right)?, denominator)
}

/// How long it is until `later`. `None` if that is not later, as when a clock starts again.
pub(crate) fn time_until(later: Rational, start: Rational) -> Option<Rational> {
    difference(later, start).filter(|length| length.numerator > 0)
}

/// Both numerators over the denominator that comes last.
fn shared(one: Rational, other: Rational) -> [i128; 3] {
    [
        i128::from(one.numerator) * i128::from(other.denominator),
        i128::from(other.numerator) * i128::from(one.denominator),
        i128::from(one.denominator) * i128::from(other.denominator),
    ]
}

/// Products of times in nanoseconds only fit after they are in lowest terms.
fn fitted(numerator: i128, denominator: i128) -> Option<Rational> {
    if denominator == 0 {
        return None;
    }
    let (mut divisor, mut rest) = (numerator.unsigned_abs(), denominator.unsigned_abs());
    while rest != 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    let divisor = i128::try_from(divisor).ok()? * denominator.signum();
    Some(Rational::new(
        i64::try_from(numerator / divisor).ok()?,
        i64::try_from(denominator / divisor).ok()?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_only_passes_until_something_later() {
        let [early, late] = [1, 3].map(|seconds| Rational::new(seconds, 2));
        assert_eq!(time_until(late, early), Some(Rational::new(1, 1)));
        assert_eq!(time_until(early, late), None);
        assert_eq!(time_until(early, early), None);
    }

    #[test]
    fn times_in_nanoseconds_fit() {
        let hour = Rational::new(3_600_000_000_001, 1_000_000_000);
        let frame = Rational::new(41_708_333, 1_000_000_000);
        let later = Rational::new(3_600_041_708_334, 1_000_000_000);
        assert_eq!(sum(hour, frame), later.reduced());
        assert_eq!(difference(later, hour), Some(frame));
        let half = multiplied(frame, Rational::new(1, 2));
        assert_eq!(half, Some(Rational::new(41_708_333, 2_000_000_000)));
        assert_eq!(divided(frame, frame), Some(Rational::new(1, 1)));
    }

    #[test]
    fn what_does_not_fit_is_none() {
        let (least, most) = (Rational::new(i64::MIN, 1), Rational::new(i64::MAX, 1));
        let none = Rational::new(1, 0);
        assert_eq!(sum(most, most), None);
        assert_eq!(difference(least, least), Some(Rational::new(0, 1)));
        assert_eq!(multiplied(least, Rational::new(-1, 1)), None);
        assert_eq!((multiplied(none, most), sum(none, none)), (None, None));
        assert_eq!(divided(most, Rational::new(0, 1)), None);
    }

    #[test]
    fn results_are_in_lowest_terms() {
        let (long, short) = (Rational::new(i64::MAX, 6), Rational::new(6, i64::MAX));
        assert_eq!(multiplied(long, short), Some(Rational::new(1, 1)));
        // Denominators are positive.
        let below = multiplied(Rational::new(1, -2), Rational::new(1, 1));
        assert_eq!(below, Some(Rational::new(-1, 2)));
    }
}

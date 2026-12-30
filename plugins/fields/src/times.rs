//! When frames are shown if their number changes.

use revontulet_api::FrameProperties;
use revontulet_api::Rational;

/// Which of two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Moment {
    First,
    Second,
}

impl Moment {
    /// The moment of frame `n` of a clip with a frame for each field.
    pub(crate) fn of(n: usize) -> Self {
        if n.is_multiple_of(2) {
            Self::First
        } else {
            Self::Second
        }
    }
}

/// `amount` times `numerator / denominator`, or `None` if it does not fit.
pub(crate) fn multiplied(amount: Rational, numerator: i64, denominator: i64) -> Option<Rational> {
    fitted(
        i128::from(amount.numerator) * i128::from(numerator),
        i128::from(amount.denominator) * i128::from(denominator),
    )
}

/// When frame `n` is shown, in seconds, or `None` if it does not fit.
pub(crate) fn time_of(n: usize, rate: Rational) -> Option<Rational> {
    multiplied(length(rate)?, i64::try_from(n).ok()?, 1)
}

/// How long a frame is shown.
pub(crate) fn length(rate: Rational) -> Option<Rational> {
    Rational::new(rate.denominator, rate.numerator).reduced()
}

/// The sum, or `None` if it does not fit.
pub(crate) fn sum(one: Rational, other: Rational) -> Option<Rational> {
    let left = i128::from(one.numerator) * i128::from(other.denominator);
    let right = i128::from(other.numerator) * i128::from(one.denominator);
    let denominator = i128::from(one.denominator) * i128::from(other.denominator);
    fitted(left.checked_add(right)?, denominator)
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

/// Shows a frame for the first or second half of its time.
pub(crate) fn halve(properties: &mut FrameProperties, moment: Moment, rate: Option<Rational>) {
    let whole = properties.duration.or_else(|| length(rate?));
    let half = whole.and_then(|whole| multiplied(whole, 1, 2));
    properties.duration = properties.duration.and(half);
    if moment == Moment::Second {
        properties.timestamp = properties.timestamp.and_then(|start| sum(start, half?));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_of_nanoseconds_fit() {
        let mut frame = FrameProperties::default();
        frame.timestamp = Some(Rational::new(3_600_000_000_001, 1_000_000_000));
        frame.duration = Some(Rational::new(41_708_333, 1_000_000_000));
        halve(&mut frame, Moment::Second, None);
        let expected = Rational::new(7_200_041_708_335, 2_000_000_000);
        assert_eq!(frame.timestamp, expected.reduced());
        assert_eq!(
            frame.duration,
            Some(Rational::new(41_708_333, 2_000_000_000))
        );
    }

    #[test]
    fn what_does_not_fit_is_none() {
        let most = Rational::new(i64::MAX, 1);
        assert_eq!((multiplied(most, 2, 1), sum(most, most)), (None, None));
        assert_eq!(multiplied(most, 1, 0), None);
        assert_eq!(multiplied(most, 2, 2), Some(most));
        // Denominators are positive.
        let below = multiplied(Rational::new(1, -2), 1, 1);
        assert_eq!(below, Some(Rational::new(-1, 2)));
    }

    #[test]
    fn a_missing_duration_stays_missing() {
        let mut frame = FrameProperties::default();
        frame.timestamp = Some(Rational::new(1, 1));
        halve(&mut frame, Moment::Second, Some(Rational::new(25, 1)));
        assert_eq!(frame.timestamp, Some(Rational::new(51, 50)));
        assert_eq!(frame.duration, None);
    }
}

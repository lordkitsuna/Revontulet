//! When frames are shown if there are twice as many.

use revontulet_api::FrameProperties;
use revontulet_api::Rational;

/// `amount` times `numerator / denominator`, or `None` if it does not fit.
pub(crate) fn multiplied(amount: Rational, numerator: i64, denominator: i64) -> Option<Rational> {
    let amount = amount.reduced()?;
    let numerator = amount.numerator.checked_mul(numerator)?;
    Rational::new(numerator, amount.denominator.checked_mul(denominator)?).reduced()
}

/// The sum, or `None` if it does not fit.
fn sum(one: Rational, other: Rational) -> Option<Rational> {
    let (one, other) = (one.reduced()?, other.reduced()?);
    let left = one.numerator.checked_mul(other.denominator)?;
    let right = other.numerator.checked_mul(one.denominator)?;
    let denominator = one.denominator.checked_mul(other.denominator)?;
    Rational::new(left.checked_add(right)?, denominator).reduced()
}

/// Which of two fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Moment {
    First,
    Second,
}

/// Shows a frame for the first or second half of its time.
pub(crate) fn halve(properties: &mut FrameProperties, moment: Moment, rate: Option<Rational>) {
    let length = |rate: Rational| Rational::new(rate.denominator, rate.numerator).reduced();
    let whole = properties.duration.or_else(|| length(rate?));
    let half = whole.and_then(|whole| multiplied(whole, 1, 2));
    properties.duration = properties.duration.and(half);
    if moment == Moment::Second {
        properties.timestamp = properties.timestamp.and_then(|start| sum(start, half?));
    }
}

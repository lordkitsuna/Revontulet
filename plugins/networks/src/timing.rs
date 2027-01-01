//! When the frames are shown that are made between others.

use revontulet_api::FrameProperties;
use revontulet_api::Rational;

/// Where the new frames are among the old ones.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Timing {
    /// How many times as many frames there are.
    times: Rational,
}

/// Where a new frame is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// The old frame before it, or at the same time.
    pub before: usize,
    /// How far it is on the way to the next one: this over `whole`, and less than that.
    part: u64,
    whole: u64,
}

impl Timing {
    /// `times` is above 0 and in lowest terms.
    pub(crate) fn new(times: Rational) -> Self {
        Self { times }
    }

    /// How many new frames there are. `None` if there are too many to count.
    pub(crate) fn count(self, frames: usize) -> Option<usize> {
        let count = frames as u128 * u128::from(self.times.numerator.unsigned_abs());
        usize::try_from(count.div_ceil(self.times.denominator.unsigned_abs().into())).ok()
    }

    pub(crate) fn place(self, n: usize) -> Place {
        let whole = self.times.numerator.unsigned_abs();
        let at = n as u128 * u128::from(self.times.denominator.unsigned_abs());
        Place {
            // Not more than there were frames, and the rest is less than `whole`.
            before: (at / u128::from(whole)) as usize,
            part: (at % u128::from(whole)) as u64,
            whole,
        }
    }

    pub(crate) fn rate(self, rate: Rational) -> Option<Rational> {
        multiplied(rate, self.times)
    }

    /// Sets when a new frame is shown, and for how long. Times that do not fit are left out.
    /// `rate` is that of the clip before.
    pub(crate) fn set_time(
        self,
        properties: &mut FrameProperties,
        next: Option<&FrameProperties>,
        place: Place,
        rate: Option<Rational>,
    ) {
        let start = properties.timestamp;
        let until_next = next
            .and_then(|next| time_until(next.timestamp?, start?))
            .or(properties.duration)
            .or_else(|| divided(Rational::new(1, 1), rate?));
        let duration = properties.duration;
        properties.duration = duration.and_then(|duration| divided(duration, self.times));
        if place.is_at_frame() {
            return;
        }
        properties.picture_type = None;
        properties.timestamp = start.and_then(|start| place.time(start, until_next?));
    }
}

impl Place {
    /// From 0 to 1.
    pub(crate) fn share(self) -> f32 {
        (self.part as f64 / self.whole as f64) as f32
    }

    pub(crate) fn is_nearer_to_next(self) -> bool {
        self.part > self.whole - self.part
    }

    pub(crate) fn is_at_frame(self) -> bool {
        self.part == 0
    }

    /// When it is shown, if the frame before is at `start` and the next one `length` later.
    fn time(self, start: Rational, length: Rational) -> Option<Rational> {
        let part = i64::try_from(self.part).ok()?;
        let whole = i64::try_from(self.whole).ok()?;
        let later = multiplied(length, Rational::new(part, whole))?;
        let [start_part, later_part, denominator] = shared(start, later);
        fitted(start_part.checked_add(later_part)?, denominator)
    }
}

fn multiplied(one: Rational, other: Rational) -> Option<Rational> {
    fitted(
        i128::from(one.numerator) * i128::from(other.numerator),
        i128::from(one.denominator) * i128::from(other.denominator),
    )
}

pub(crate) fn divided(one: Rational, other: Rational) -> Option<Rational> {
    fitted(
        i128::from(one.numerator) * i128::from(other.denominator),
        i128::from(one.denominator) * i128::from(other.numerator),
    )
}

/// How long it is until `later`. `None` if that is not later, as when a clock starts again.
fn time_until(later: Rational, start: Rational) -> Option<Rational> {
    let [later, start, denominator] = shared(later, start);
    let length = fitted(later.checked_sub(start)?, denominator)?;
    (length.numerator > 0).then_some(length)
}

/// Both numerators over the denominator that comes last.
fn shared(one: Rational, other: Rational) -> [i128; 3] {
    [
        i128::from(one.numerator) * i128::from(other.denominator),
        i128::from(other.numerator) * i128::from(one.denominator),
        i128::from(one.denominator) * i128::from(other.denominator),
    ]
}

/// Products of times in nanoseconds only fit after they are in lowest terms. `None` if they do not
/// fit even then.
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
    fn new_frames_lie_between_old_ones() {
        // From 24 to 60 frames per second.
        let timing = Timing::new(Rational::new(5, 2));
        assert_eq!((timing.count(4), timing.count(3)), (Some(10), Some(8)));
        let rate = timing.rate(Rational::new(24, 1));
        assert_eq!(rate, Some(Rational::new(60, 1)));
        let places = (0..6).map(|n| timing.place(n));
        let places = places.map(|place| (place.before, place.share()));
        let expected = [(0, 0.0), (0, 0.4), (0, 0.8), (1, 0.2), (1, 0.6), (2, 0.0)];
        assert!(places.eq(expected), "the places of the first frames");
        let fewer = Timing::new(Rational::new(2, 5));
        assert_eq!((fewer.count(5), fewer.count(6)), (Some(2), Some(3)));
        assert_eq!(fewer.place(1).before, 2);
    }

    #[test]
    fn times_are_kept_exact() {
        let timing = Timing::new(Rational::new(5, 2));
        let mut frame = FrameProperties::default();
        frame.timestamp = Some(Rational::new(1, 24));
        frame.duration = Some(Rational::new(1, 24));
        let mut next = frame.clone();
        // It comes late.
        next.timestamp = Some(Rational::new(1, 8));
        let time = |n, next: Option<&FrameProperties>| {
            let mut made = frame.clone();
            timing.set_time(&mut made, next, timing.place(n), None);
            (made.timestamp, made.duration)
        };
        let duration = Some(Rational::new(1, 60));
        // 1/24 and 2/5 of 1/12 or of 1/24.
        assert_eq!(time(1, Some(&next)), (Some(Rational::new(3, 40)), duration));
        assert_eq!(time(1, None), (Some(Rational::new(7, 120)), duration));
        assert_eq!(time(0, None), (Some(Rational::new(1, 24)), duration));
        // The clock starts again.
        let mut first = next;
        first.timestamp = Some(Rational::new(0, 1));
        assert_eq!(time(1, Some(&first)), time(1, None));
    }

    #[test]
    fn the_frame_rate_stands_in_for_a_duration() {
        let mut frame = FrameProperties::default();
        frame.timestamp = Some(Rational::new(1, 1));
        let timing = Timing::new(Rational::new(2, 1));
        let rate = Some(Rational::new(25, 1));
        timing.set_time(&mut frame, None, timing.place(1), rate);
        assert_eq!(frame.timestamp, Some(Rational::new(51, 50)));
        assert_eq!(frame.duration, None);
    }

    #[test]
    fn what_does_not_fit_is_left_out() {
        let most = Rational::new(i64::MAX, 1);
        assert_eq!(multiplied(most, most), None);
        assert_eq!(divided(most, Rational::new(0, 1)), None);
        assert_eq!(time_until(most, Rational::new(-1, 1)), None);
    }
}

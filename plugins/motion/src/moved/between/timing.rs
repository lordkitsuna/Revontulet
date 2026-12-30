//! When the new frames are shown.

use revontulet_api::FrameProperties;
use revontulet_api::Rational;

use crate::times;

/// Where the new frames are among the old ones.
#[derive(Clone, Copy, Debug)]
pub(super) struct Timing {
    /// How many times as many frames there are.
    times: Rational,
}

/// The place of a new frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    /// The old frame before it, or at the same time.
    pub before: usize,
    /// How far it is on the way to the next one: this over `whole`.
    part: u64,
    whole: u64,
}

impl Place {
    /// From 0 to 1.
    pub(super) fn share(self) -> f32 {
        (self.part as f64 / self.whole as f64) as f32
    }

    /// The same in steps of 1/1024, for calculations in whole numbers.
    pub(super) fn steps(self) -> i32 {
        ((self.part as f64 / self.whole as f64) * 1024.0).round() as i32
    }

    pub(super) fn is_nearer_to_next(self) -> bool {
        self.part > self.whole - self.part
    }

    pub(super) fn is_at_frame(self) -> bool {
        self.part == 0
    }
}

impl Timing {
    /// `times` is above 0 and in lowest terms.
    pub(super) fn new(times: Rational) -> Self {
        Self { times }
    }

    /// How many new frames there are. `None` if there are too many to count.
    pub(super) fn count(self, frames: usize) -> Option<usize> {
        let numerator = self.times.numerator.unsigned_abs();
        let count = frames as u128 * u128::from(numerator);
        usize::try_from(count.div_ceil(self.times.denominator.unsigned_abs().into())).ok()
    }

    pub(super) fn place(self, n: usize) -> Place {
        let whole = self.times.numerator.unsigned_abs();
        let at = n as u128 * u128::from(self.times.denominator.unsigned_abs());
        Place {
            // Not more than there were frames, and the rest is less than `whole`.
            before: (at / u128::from(whole)) as usize,
            part: (at % u128::from(whole)) as u64,
            whole,
        }
    }

    pub(super) fn rate(self, rate: Rational) -> Option<Rational> {
        times::multiplied(rate, self.times)
    }

    /// Sets when a new frame is shown, and for how long. Times that do not fit are left out.
    /// `rate` is that of the clip before.
    pub(super) fn set_time(
        self,
        properties: &mut FrameProperties,
        next: Option<&FrameProperties>,
        place: Place,
        rate: Option<Rational>,
    ) {
        let start = properties.timestamp;
        let until_next = next
            .and_then(|next| times::difference(next.timestamp?, start?))
            .or(properties.duration)
            .or_else(|| times::divided(Rational::new(1, 1), rate?));
        let turned = Rational::new(self.times.denominator, self.times.numerator);
        properties.duration = properties
            .duration
            .and_then(|duration| times::multiplied(duration, turned));
        if place.is_at_frame() {
            return;
        }
        properties.picture_type = None;
        properties.timestamp = start.and_then(|start| {
            let part = Rational::new(
                i64::try_from(place.part).ok()?,
                i64::try_from(place.whole).ok()?,
            );
            times::sum(start, times::multiplied(until_next?, part)?)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_frames_lie_between_old_ones() {
        // From 24 to 60 frames per second.
        let timing = Timing::new(Rational::new(5, 2));
        assert_eq!(timing.count(4), Some(10));
        assert_eq!(timing.count(3), Some(8));
        assert_eq!(
            timing.rate(Rational::new(24, 1)),
            Some(Rational::new(60, 1))
        );
        let places: Vec<_> = (0..6).map(|n| timing.place(n)).collect();
        let places = places.iter().map(|place| (place.before, place.share()));
        let expected = [(0, 0.0), (0, 0.4), (0, 0.8), (1, 0.2), (1, 0.6), (2, 0.0)];
        assert!(places.eq(expected));
        assert_eq!(timing.place(1).steps(), 410);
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
        // The frame knows better than the clip how long it is shown.
        let mut made = frame.clone();
        timing.set_time(&mut made, None, timing.place(1), Some(Rational::new(1, 1)));
        assert_eq!(made.timestamp, Some(Rational::new(7, 120)));
    }

    #[test]
    fn the_frame_rate_stands_in_for_a_duration() {
        let mut frame = FrameProperties::default();
        frame.timestamp = Some(Rational::new(1, 1));
        let timing = Timing::new(Rational::new(2, 1));
        timing.set_time(
            &mut frame,
            None,
            timing.place(1),
            Some(Rational::new(25, 1)),
        );
        assert_eq!(frame.timestamp, Some(Rational::new(51, 50)));
        assert_eq!(frame.duration, None);
    }
}

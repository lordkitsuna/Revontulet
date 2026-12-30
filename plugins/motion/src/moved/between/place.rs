//! Where a new frame is between two others.

use revontulet_api::Rational;

use crate::times;

/// Where a new frame is, between two others.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Place {
    /// The other frame before it, or at the same time.
    pub before: usize,
    /// How far it is on the way to the next one: this over `whole`, and less than that.
    pub part: u64,
    pub whole: u64,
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

    /// When it is shown, if the frame before is at `start` and the next one `length` later.
    /// `None` if that does not fit.
    pub(super) fn time(self, start: Rational, length: Rational) -> Option<Rational> {
        let part = Rational::new(
            i64::try_from(self.part).ok()?,
            i64::try_from(self.whole).ok()?,
        );
        times::sum(start, times::multiplied(length, part)?)
    }
}

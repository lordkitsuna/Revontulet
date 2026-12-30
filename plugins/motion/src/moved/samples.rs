//! Samples to calculate with.

use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// One step of 8-bit video.
pub(super) fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

pub(super) trait Number: Sample {
    fn to_float(self) -> f32;
    /// Rounds, and stays from 0 to `most`.
    fn from_float(number: f32, most: f32) -> Self;
}

impl Number for u8 {
    fn to_float(self) -> f32 {
        self.into()
    }

    fn from_float(number: f32, most: f32) -> Self {
        (number.clamp(0.0, most) + 0.5) as Self
    }
}

impl Number for u16 {
    fn to_float(self) -> f32 {
        self.into()
    }

    fn from_float(number: f32, most: f32) -> Self {
        (number.clamp(0.0, most) + 0.5) as Self
    }
}

impl Number for f32 {
    fn to_float(self) -> f32 {
        self
    }

    fn from_float(number: f32, _most: f32) -> Self {
        number
    }
}

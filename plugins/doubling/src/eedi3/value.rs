//! Samples as numbers to calculate with.

use crate::sangnom::Exact;

/// A sample whose value a float holds exactly.
pub(super) trait Value: Exact {
    fn value(self) -> f32;

    /// The nearest sample, held to the range from 0 to `most` for whole numbers.
    fn made(value: f32, most: Option<u16>) -> Self;
}

impl Value for u8 {
    fn value(self) -> f32 {
        self.into()
    }

    fn made(value: f32, _most: Option<u16>) -> Self {
        (value + 0.5).floor().clamp(0.0, 255.0) as Self
    }
}

impl Value for u16 {
    fn value(self) -> f32 {
        self.into()
    }

    fn made(value: f32, most: Option<u16>) -> Self {
        let most = most.unwrap_or(Self::MAX);
        (value + 0.5).floor().clamp(0.0, most.into()) as Self
    }
}

impl Value for f32 {
    fn value(self) -> f32 {
        self
    }

    fn made(value: f32, _most: Option<u16>) -> Self {
        value
    }
}

//! Where black and white are.

use revontulet_api::SampleFormat;

/// White of a mask, which is the largest number of its format, as formulas see it.
pub(crate) fn mask_white(sample: SampleFormat) -> f32 {
    sample.max_value().map_or(255.0, |most| {
        let most = f32::from(most);
        most * 256.0 / (most + 1.0)
    })
}

/// Black and white as formulas see them, in steps of 8-bit video.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Levels {
    pub black: f32,
    pub white: f32,
}

impl Levels {
    /// Takes whole numbers for limited range, as nearly all video has.
    pub(crate) fn of(sample: SampleFormat) -> Self {
        if sample == SampleFormat::F32 {
            Self {
                black: 0.0,
                white: 255.0,
            }
        } else {
            Self {
                black: 16.0,
                white: 235.0,
            }
        }
    }

    /// The number at `part` of the way from black to white.
    pub(crate) fn at(self, part: f32) -> f32 {
        self.black + part * (self.white - self.black)
    }
}

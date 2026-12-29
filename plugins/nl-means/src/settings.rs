//! How to denoise.

use revontulet_api::Error;
use revontulet_api::Result;

/// How to denoise. The time taken grows with the number of samples compared:
/// `(2 * frames + 1) * (2 * search + 1)²`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct NlMeansSettings {
    /// How different two patches of the first plane, or of any RGB plane, may
    /// be and still count as alike: the root of their mean squared difference,
    /// in steps of 8-bit video, whatever the sample format. Two or three times
    /// the noise is a good start. 0 leaves the planes alone.
    pub strength: f32,
    /// The same for U and V.
    pub chroma_strength: f32,
    /// Frames to look at before and after each frame, up to 8.
    pub frames: u8,
    /// Samples to look at on each side, up to 16.
    pub search: u8,
    /// Size of a patch on each side of its middle, up to 8.
    pub patch: u8,
}

impl Default for NlMeansSettings {
    fn default() -> Self {
        Self {
            strength: 4.0,
            chroma_strength: 4.0,
            frames: 1,
            search: 2,
            patch: 3,
        }
    }
}

impl NlMeansSettings {
    /// Fails if a setting makes no sense.
    pub(crate) fn check(&self, filter: &'static str) -> Result<()> {
        let invalid = |argument, reason| Error::InvalidArgument {
            filter,
            argument,
            reason,
        };
        for (argument, strength) in [
            ("strength", self.strength),
            ("chroma_strength", self.chroma_strength),
        ] {
            if !(0.0..=255.0).contains(&strength) {
                let reason = format!("it is {strength}, but must be from 0 to 255");
                return Err(invalid(argument, reason));
            }
        }
        for (argument, value, most) in [
            ("frames", self.frames, 8),
            ("search", self.search, 16),
            ("patch", self.patch, 8),
        ] {
            if value > most {
                let reason = format!("it is {value}, but must be at most {most}");
                return Err(invalid(argument, reason));
            }
        }
        Ok(())
    }
}

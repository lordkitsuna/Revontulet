//! How to denoise.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;

/// How much a patch counts that differs from the one it is compared with. Both count fully when
/// they are equal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum NlMeansWeighting {
    /// Less and less up to the strength, and from there on not at all.
    #[default]
    Compact,
    /// By a bell curve, as in the paper and by default in KNLMeansCL. At the strength it is
    /// 37 %, and beyond that it still counts a little. The same strength removes more noise
    /// than with `Compact`, and more detail.
    Gaussian,
}

/// How to denoise. The time taken grows with the number of samples compared:
/// `(2 * frames + 1) * (2 * search_radius + 1)²`.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct NlMeansSettings {
    /// How different two patches of the first plane, or of any RGB plane, may be and still count as
    /// alike: the root of their mean squared difference, in steps of 8-bit video, whatever the
    /// sample format. Two or three times the noise is a good start. 0 leaves the planes alone. From
    /// 0 to 255, and 4 by default.
    pub strength: f32,
    /// The same for U and V. 4 by default.
    pub chroma_strength: f32,
    /// Frames to look at before and after each frame, up to 8. 1 by default.
    pub frames: usize,
    /// Samples to look at on each side, up to 16. 2 by default.
    pub search_radius: usize,
    /// Size of a patch on each side of its middle, up to 8. 3 by default.
    pub patch_radius: usize,
    /// How much patches count that are not quite alike. [`NlMeansWeighting::Compact`] by default.
    pub weights: NlMeansWeighting,
    /// Patches are compared in this clip, if there is one. That can be a cleaner version of the clip,
    /// in which it is easier to see what is alike, or the picture that belongs to a clip of
    /// differences. The strength is then about what is left of the noise in the guide. None by
    /// default.
    pub guide: Option<Clip>,
}

impl Default for NlMeansSettings {
    fn default() -> Self {
        Self {
            strength: 4.0,
            chroma_strength: 4.0,
            frames: 1,
            search_radius: 2,
            patch_radius: 3,
            weights: NlMeansWeighting::Compact,
            guide: None,
        }
    }
}

impl NlMeansSettings {
    /// Fails if a setting makes no sense.
    pub(crate) fn check(&self, filter: &'static str) -> Result<()> {
        let invalid = |argument, reason| Error::invalid_argument(filter, argument, reason);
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
            ("search_radius", self.search_radius, 16),
            ("patch_radius", self.patch_radius, 8),
        ] {
            if value > most {
                let reason = format!("it is {value}, but must be at most {most}");
                return Err(invalid(argument, reason));
            }
        }
        Ok(())
    }
}

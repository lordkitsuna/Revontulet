//! The settings of QTGMC.

use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_doubling::Nnedi3Neurons;
use revontulet_doubling::Nnedi3Prescreen;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::Nnedi3Window;
use revontulet_frequency::DfttestSettings;

/// How [`qtgmc`](crate::ScriptsExt::qtgmc) and
/// [`remove_shimmer`](crate::ScriptsExt::remove_shimmer) work. The defaults suit most video.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct QtgmcSettings {
    /// Whether whole numbers use the full range, for the motion search. `Limited` by default, as
    /// in nearly all video. It makes no difference for floats.
    pub range: ColourRange,
    /// How nnedi3 fills in the missing rows. By default it looks at 16 by
    /// 6 samples with 256 neurons, both networks and the most careful of the newer prescreeners.
    pub interpolation: Nnedi3Settings,
    /// What to do with the noise of the source. The means take a part of it away. `None`, the
    /// default, leaves it at that.
    pub noise: Option<QtgmcNoise>,
    /// How many frames before and after to use for the first mean along the motion, from 0 to 3.
    /// More remove more shimmer, and can blur. 2 by default. The weights are those of a binomial
    /// blur.
    pub smooth_frames: usize,
    /// The `most_difference` of that mean, as for `degrain`. 320 by default, which does what 640 does in
    /// the original: that counts differences about twice.
    pub smooth_difference: f32,
    /// How often to bring the result back to what the source shows. [`QtgmcSourceMatch::Off`] by
    /// default.
    pub source_match: QtgmcSourceMatch,
    /// Where to put the rows of the source back. [`QtgmcLossless::Off`] by default.
    pub lossless: QtgmcLossless,
    /// How much to sharpen what the means have blurred, from 0 to 10. `None`, the default, is 1,
    /// or 0 with a `source_match`.
    pub sharpness: Option<f32>,
    /// Makes edges between rows stronger, as the means over time blur those the most. Smaller is
    /// stronger, from 0 to 255 in steps of 8-bit video. 1 by default, and `None` is not at all.
    pub sharpness_margin: Option<f32>,
    /// How much thinner to make horizontal edges, from 0 to 1. 0 by default.
    pub thinning: f32,
    /// When to take large, soft changes by sharpening back. [`QtgmcBackBlend::Both`] by default.
    pub back_blend: QtgmcBackBlend,
    /// How to keep sharpening from going too far. Without sharpening it does nothing. `None`, the
    /// default, is [`QtgmcSharpenLimit::OverTime`], or [`QtgmcSharpenLimit::Off`] with a `source_match`.
    pub limit: Option<QtgmcSharpenLimit>,
    /// Whether to limit after the last mean instead of before it. That is sharper, but can show
    /// more faults. Off by default.
    pub limits_last: bool,
    /// How far the limit looks, in samples or frames, from 1 to 3. More allows more sharpening. 1
    /// by default.
    pub limit_radius: usize,
    /// How far to let samples go beyond the limit, from 0 to 255 in steps of 8-bit video. 0 by
    /// default.
    pub limit_margin: f32,
    /// How many frames before and after to use for the last mean, from 0 to 3. More clean more,
    /// and can blur. 1 by default.
    pub final_frames: usize,
    /// The `most_difference` of that mean. 128 by default, for 256 in the original.
    pub final_difference: f32,
}

/// How [`repair_deinterlaced`](crate::ScriptsExt::repair_deinterlaced) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RepairDeinterlacedSettings {
    /// The steps that are those of [`qtgmc`](crate::ScriptsExt::qtgmc).
    pub qtgmc: QtgmcSettings,
    /// How much a frame has to differ from the next one, along the motion, for the rows that are
    /// filled in to take the place of its own completely. Below that they are mixed. At the end of
    /// a scene the frame before counts. In the measure of
    /// [`MotionMaskKind::Difference`](revontulet_motion::MotionMaskKind::Difference), 0 or from
    /// 0.001 to 16384. 0 always takes the filled in ones. 80 by default, which does about what 10
    /// does in the original.
    pub difference: f32,
}

impl Default for RepairDeinterlacedSettings {
    fn default() -> Self {
        Self {
            qtgmc: QtgmcSettings::default(),
            difference: 80.0,
        }
    }
}

impl RepairDeinterlacedSettings {
    pub(super) fn validate(&self, name: &'static str) -> Result<()> {
        // The mask cannot tell less than the smallest.
        if self.difference != 0.0 && !(0.001..=MOST_STRENGTH).contains(&self.difference) {
            let found = self.difference;
            let reason = format!("it is {found}, but must be 0 or from 0.001 to {MOST_STRENGTH}");
            return Err(invalid(name, "difference", reason));
        }
        Ok(())
    }
}

/// How to find noise before the means along the motion, to give a part of it back or to go on
/// without it.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct QtgmcNoise {
    /// What tells noise from the picture. By default it looks at 2 frames before and after.
    pub denoiser: DfttestSettings,
    /// Whether the denoiser sees the frames around as if nothing had moved. Better where there is
    /// motion, and slower. On by default.
    pub is_along_motion: bool,
    /// Whether all else is made from the source without its noise. Off by default: then the noise
    /// is only looked for to give it back.
    pub cleans_source: bool,
    /// Where the noise of the missing rows comes from. Only [`qtgmc`](crate::ScriptsExt::qtgmc) takes
    /// other than the default, as full frames have noise in all rows. This and
    /// `is_steady` only count if a part is given back.
    pub rows: QtgmcNoiseRows,
    /// Whether to mix the noise with that of the next frame, so it flickers less. On by default.
    pub is_steady: bool,
    /// How much of the noise to give back before the last mean, from 0 to 2. That keeps what is
    /// the same in frames in a row. 0 by default. [`QtgmcLossless::AtTheEnd`] takes it out of the
    /// source's rows again.
    pub part_before_last_mean: f32,
    /// How much of it to give back at the end, from 0 to 2. 0.3 by default, with which grain is about
    /// as strong as in the source. With `cleans_source` it takes 1 for that.
    /// Without that, [`QtgmcLossless::AtTheEnd`] leaves the source's rows as they are: they have all
    /// their noise.
    pub part_at_the_end: f32,
}

/// Where the noise of the rows comes from that a field does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum QtgmcNoiseRows {
    /// It is new, and about 70 % as strong as in the rows around.
    #[default]
    Generated,
    /// From the next field, which has these rows. So half of the noise is one frame early. The last
    /// frame has no next field, and gets it from the rows above and below.
    FromNextField,
    /// From the rows above and below, on a cubic curve. That is coarse.
    Interpolated,
}

impl Default for QtgmcNoise {
    fn default() -> Self {
        let mut denoiser = DfttestSettings::default();
        denoiser.frames = 2;
        Self {
            denoiser,
            is_along_motion: true,
            cleans_source: false,
            rows: QtgmcNoiseRows::default(),
            is_steady: true,
            part_before_last_mean: 0.0,
            part_at_the_end: 0.3,
        }
    }
}

impl QtgmcNoise {
    pub(super) fn is_given_back(&self) -> bool {
        self.part_before_last_mean > 0.0 || self.part_at_the_end > 0.0
    }

    /// How far the motion has to be known.
    pub(super) fn motion_frames(&self) -> usize {
        let denoiser = if self.is_along_motion {
            self.denoiser.frames
        } else {
            0
        };
        denoiser.max(usize::from(self.is_steady && self.is_given_back()))
    }

    fn validate(&self, name: &'static str) -> Result<()> {
        let parts = [
            ("noise.part_before_last_mean", self.part_before_last_mean),
            ("noise.part_at_the_end", self.part_at_the_end),
        ];
        for (argument, found) in parts {
            if !(0.0..=2.0).contains(&found) {
                let reason = format!("it is {found}, but must be from 0 to 2");
                return Err(invalid(name, argument, reason));
            }
        }
        if !self.cleans_source && !self.is_given_back() {
            let reason = "it would do nothing: give a part back, or set `cleans_source`";
            return Err(invalid(name, "noise", reason.to_owned()));
        }
        Ok(())
    }
}

/// How to get closer to the source. A mean along the motion loses detail. This finds out how much,
/// by putting the fields of the result in the place of the source's. It is slow, brings noise
/// back, and needs `smooth_frames` above 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum QtgmcSourceMatch {
    /// Not at all.
    #[default]
    Off,
    /// Once.
    Once,
    /// Once, and then what is still missing. Nearly all detail comes back, and some jagged edges.
    Twice,
    /// The same with one step more, for fewer jagged edges.
    ThreeTimes,
}

/// Where the rows of the source take the place of those that were smoothed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum QtgmcLossless {
    /// Nowhere.
    #[default]
    Off,
    /// Before sharpening. The result is close to the source and has few faults. The same as `Off`
    /// if `smooth_frames` is 0.
    BeforeSharpening,
    /// At the end, so the result holds the source's rows as they are. With
    /// [`cleans_source`](QtgmcNoise::cleans_source), they are those without noise, and what is given
    /// back comes on top. Combs can stay where the
    /// other rows do not fit them.
    AtTheEnd,
}

/// Sharpening changes narrow and wide things. This takes the wide changes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum QtgmcBackBlend {
    /// Never.
    Off,
    /// Before the limit. The weakest.
    BeforeLimit,
    /// After the limit. The strongest. The same as `BeforeLimit` with `limits_last`, or without a
    /// limit.
    AfterLimit,
    /// Both.
    #[default]
    Both,
}

/// What a sharpened sample is held to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QtgmcSharpenLimit {
    /// Nothing.
    Off,
    /// The smallest and the largest sample around it.
    Around,
    /// The smallest and the largest sample at its place in the frames around, moved along.
    OverTime,
}

impl Default for QtgmcSettings {
    fn default() -> Self {
        let mut interpolation = Nnedi3Settings::default();
        interpolation.window = Nnedi3Window::W16H6;
        interpolation.neurons = Nnedi3Neurons::N256;
        interpolation.both_networks = true;
        interpolation.prescreen = Nnedi3Prescreen::Level2;
        Self {
            range: ColourRange::Limited,
            interpolation,
            noise: None,
            smooth_frames: 2,
            smooth_difference: 320.0,
            source_match: QtgmcSourceMatch::default(),
            lossless: QtgmcLossless::default(),
            sharpness: None,
            sharpness_margin: Some(1.0),
            thinning: 0.0,
            back_blend: QtgmcBackBlend::default(),
            limit: None,
            limits_last: false,
            limit_radius: 1,
            limit_margin: 0.0,
            final_frames: 1,
            final_difference: 128.0,
        }
    }
}

/// 64 samples cannot differ by more.
const MOST_STRENGTH: f32 = 16_384.0;

pub(super) fn invalid(name: &'static str, argument: &'static str, reason: String) -> Error {
    Error::invalid_argument(name, argument, reason)
}

impl QtgmcSettings {
    /// `name` is the function that was called.
    pub(super) fn validate(&self, name: &'static str) -> Result<()> {
        if self.range == ColourRange::Unspecified {
            let reason = "it has to be `Limited` or `Full`".to_owned();
            return Err(invalid(name, "range", reason));
        }
        let frames = [
            ("smooth_frames", self.smooth_frames, 0),
            ("limit_radius", self.limit_radius, 1),
            ("final_frames", self.final_frames, 0),
        ];
        for (argument, found, least) in frames {
            if !(least..=3).contains(&found) {
                let reason = format!("it is {found}, but must be from {least} to 3");
                return Err(invalid(name, argument, reason));
            }
        }
        let numbers = [
            ("sharpness", self.sharpness(), 10.0),
            (
                "sharpness_margin",
                self.sharpness_margin.unwrap_or(0.0),
                255.0,
            ),
            ("thinning", self.thinning, 1.0),
            ("limit_margin", self.limit_margin, 255.0),
            ("smooth_difference", self.smooth_difference, MOST_STRENGTH),
            ("final_difference", self.final_difference, MOST_STRENGTH),
        ];
        for (argument, found, most) in numbers {
            if !(0.0..=most).contains(&found) {
                let reason = format!("it is {found}, but must be from 0 to {most}");
                return Err(invalid(name, argument, reason));
            }
        }
        if let Some(noise) = &self.noise {
            noise.validate(name)?;
        }
        if self.source_match != QtgmcSourceMatch::Off && self.smooth_frames == 0 {
            let reason = "it needs `smooth_frames` above 0".to_owned();
            return Err(invalid(name, "source_match", reason));
        }
        Ok(())
    }

    /// Fails if noise is to come from other rows, where no rows are missing.
    pub(super) fn refuse_noise_rows(&self, name: &'static str) -> Result<()> {
        match &self.noise {
            Some(noise) if noise.rows != QtgmcNoiseRows::default() => {
                let reason = "full frames have noise in all rows: leave it at the default";
                Err(invalid(name, "noise.rows", reason.to_owned()))
            }
            _ => Ok(()),
        }
    }

    fn matches_source(&self) -> bool {
        self.source_match != QtgmcSourceMatch::Off
    }

    pub(super) fn sharpness(&self) -> f32 {
        let default = if self.matches_source() { 0.0 } else { 1.0 };
        self.sharpness.unwrap_or(default)
    }

    /// [`QtgmcSharpenLimit::Off`] if nothing is sharpened.
    pub(super) fn limit(&self) -> QtgmcSharpenLimit {
        if self.sharpness() == 0.0 || self.blur() == 0.0 {
            return QtgmcSharpenLimit::Off;
        }
        let default = if self.matches_source() {
            QtgmcSharpenLimit::Off
        } else {
            QtgmcSharpenLimit::OverTime
        };
        self.limit.unwrap_or(default)
    }

    /// The standard deviation of both means over time together. Sharpening takes back a blur in
    /// space that is as wide.
    pub(super) fn blur(&self) -> f32 {
        let (first, last) = (self.smooth_frames as f32, self.final_frames as f32);
        (first / 2.0 + last * (last + 1.0) / 3.0).sqrt()
    }
}

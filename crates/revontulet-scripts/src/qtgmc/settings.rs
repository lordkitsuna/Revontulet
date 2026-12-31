//! The settings of QTGMC.

use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_doubling::Neurons;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::Prescreen;
use revontulet_doubling::Window;

/// How [`qtgmc`](crate::ScriptsExt::qtgmc) works. The defaults suit most video.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct QtgmcSettings {
    /// Whether whole numbers use the full range, for the motion search. `Limited` by default, as
    /// in nearly all video. It makes no difference for floats.
    pub range: ColourRange,
    /// How nnedi3 fills in the missing rows. `rows` does not count. By default it looks at 16 by
    /// 6 samples with 256 neurons, both networks and the most careful of the newer prescreeners.
    pub interpolation: Nnedi3Settings,
    /// How many frames before and after to use for the first mean along the motion, from 0 to 3.
    /// More remove more shimmer, and can blur. 2 by default. The weights are those of a binomial
    /// blur.
    pub smooth_frames: usize,
    /// The `strength` of that mean, as for `degrain`. 320 by default, which does what 640 does in
    /// the original: that counts differences about twice.
    pub smooth_strength: f32,
    /// How often to bring the result back to what the source shows.
    pub source_match: SourceMatch,
    /// Where to put the rows of the source back.
    pub lossless: Lossless,
    /// How much to sharpen what the means have blurred, from 0 to 10. `None`, the default, is 1,
    /// or 0 with a `source_match`.
    pub sharpness: Option<f32>,
    /// Makes edges between rows stronger, as the means over time blur those the most. Smaller is
    /// stronger, from 0 to 255 in steps of 8-bit video. 1 by default, and `None` is not at all.
    pub sharpness_margin: Option<f32>,
    /// How much thinner to make horizontal edges, from 0 to 1. 0 by default.
    pub thinning: f32,
    /// When to take large, soft changes by sharpening back.
    pub back_blend: BackBlend,
    /// How to keep sharpening from going too far. Without sharpening it does nothing. `None`, the
    /// default, is [`SharpenLimit::OverTime`], or [`SharpenLimit::Off`] with a `source_match`.
    pub limit: Option<SharpenLimit>,
    /// Whether to limit after the last mean instead of before it. That is sharper, but can show
    /// more faults. Off by default.
    pub limits_last: bool,
    /// How far the limit looks, in samples or frames, from 1 to 3. More allows more sharpening. 1
    /// by default.
    pub limit_radius: usize,
    /// How far to let samples go beyond the limit, in steps of 8-bit video. 0 by default.
    pub limit_margin: f32,
    /// How many frames before and after to use for the last mean, from 0 to 3. More clean more,
    /// and can blur. 1 by default.
    pub final_frames: usize,
    /// The `strength` of that mean. 128 by default, for 256 in the original.
    pub final_strength: f32,
}

/// How to get closer to the source. A mean along the motion loses detail. This finds out how much,
/// by putting the fields of the result in the place of the source's. It is slow, brings noise
/// back, and needs `smooth_frames` above 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum SourceMatch {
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
pub enum Lossless {
    /// Nowhere.
    #[default]
    Off,
    /// Before sharpening. The result is close to the source and has few faults. The same as `Off`
    /// if `smooth_frames` is 0.
    BeforeSharpening,
    /// At the end, so the result holds the source's rows as they are. Combs can stay where the
    /// other rows do not fit them.
    AtTheEnd,
}

/// Sharpening changes narrow and wide things. This takes the wide changes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackBlend {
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
pub enum SharpenLimit {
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
        interpolation.window = Window::W16H6;
        interpolation.neurons = Neurons::N256;
        interpolation.both_networks = true;
        interpolation.prescreen = Prescreen::Level2;
        Self {
            range: ColourRange::Limited,
            interpolation,
            smooth_frames: 2,
            smooth_strength: 320.0,
            source_match: SourceMatch::default(),
            lossless: Lossless::default(),
            sharpness: None,
            sharpness_margin: Some(1.0),
            thinning: 0.0,
            back_blend: BackBlend::default(),
            limit: None,
            limits_last: false,
            limit_radius: 1,
            limit_margin: 0.0,
            final_frames: 1,
            final_strength: 128.0,
        }
    }
}

/// 64 samples cannot differ by more.
const MOST_STRENGTH: f32 = 16_384.0;

pub(super) const NAME: &str = "qtgmc";

pub(super) fn invalid(argument: &'static str, reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    }
}

impl QtgmcSettings {
    pub(super) fn validate(&self) -> Result<()> {
        if self.range == ColourRange::Unspecified {
            let reason = "it has to be `Limited` or `Full`".to_owned();
            return Err(invalid("range", reason));
        }
        let frames = [
            ("smooth_frames", self.smooth_frames, 0),
            ("limit_radius", self.limit_radius, 1),
            ("final_frames", self.final_frames, 0),
        ];
        for (argument, found, least) in frames {
            if !(least..=3).contains(&found) {
                let reason = format!("it is {found}, but must be from {least} to 3");
                return Err(invalid(argument, reason));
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
            ("smooth_strength", self.smooth_strength, MOST_STRENGTH),
            ("final_strength", self.final_strength, MOST_STRENGTH),
        ];
        for (argument, found, most) in numbers {
            if !(0.0..=most).contains(&found) {
                let reason = format!("it is {found}, but must be from 0 to {most}");
                return Err(invalid(argument, reason));
            }
        }
        if self.source_match != SourceMatch::Off && self.smooth_frames == 0 {
            let reason = "it needs `smooth_frames` above 0".to_owned();
            return Err(invalid("source_match", reason));
        }
        Ok(())
    }

    fn matches_source(&self) -> bool {
        self.source_match != SourceMatch::Off
    }

    pub(super) fn sharpness(&self) -> f32 {
        let default = if self.matches_source() { 0.0 } else { 1.0 };
        self.sharpness.unwrap_or(default)
    }

    /// [`SharpenLimit::Off`] if nothing is sharpened.
    pub(super) fn limit(&self) -> SharpenLimit {
        if self.sharpness() == 0.0 || self.blur() == 0.0 {
            return SharpenLimit::Off;
        }
        let default = if self.matches_source() {
            SharpenLimit::Off
        } else {
            SharpenLimit::OverTime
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

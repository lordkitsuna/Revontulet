//! Removing strong banding, after `mdb_bilateral` and `pfdeband` of vs-jetpack (MIT,
//! Jaded-Encoding-Thaumaturgy).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_grain::DebandSettings;
use revontulet_grain::GrainExt;
use revontulet_smooth::LimitChangeSettings;
use revontulet_smooth::SmoothExt;

const NAME: &str = "remove_banding";

/// The first of three passes looks at four thirds of this, and `deband` at 255 at most.
const MAX_RADIUS: f32 = 191.0;

/// How [`remove_banding`](crate::ScriptsExt::remove_banding) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct RemoveBandingSettings {
    /// How the steps are found.
    pub method: BandingMethod,
    /// How far away to look, in luma samples, from 1 to 191. 16 by default. Wide bands need more.
    /// Where U and V have half the columns, 1 does nothing to them.
    pub radius: usize,
    /// Differences below this are banding, in steps of 8-bit video, from 0 to 128: `thr`, which is
    /// 257 times this. In RGB it is for all planes. 0 leaves the plane alone, but for the rounding
    /// of floats. About 1.01 in [`three_passes`](Self::three_passes), and 0.37 in
    /// [`below_grain`](Self::below_grain).
    pub threshold: f32,
    /// The same for U and V.
    pub chroma_threshold: f32,
    /// How much darker a sample may get, in steps of 8-bit video from 0 to 255: `dark_thr`. More is
    /// taken back. With [`BandingMethod::ThreePasses`] that is measured from what the first pass
    /// made, which has changed by up to half the threshold already. 0.6 in
    /// [`three_passes`](Self::three_passes), and 0.3 in [`below_grain`](Self::below_grain).
    pub darker: f32,
    /// How much brighter a sample may get: `bright_thr`.
    pub brighter: f32,
    /// How many times `darker` or `brighter` is taken back fully, from 1 to 65535: `elast`. 3 in
    /// [`three_passes`](Self::three_passes), and 2.5 in [`below_grain`](Self::below_grain).
    pub softness: f32,
    /// Another number looks at other samples. 0 by default.
    pub seed: u32,
}

/// How [`remove_banding`](crate::ScriptsExt::remove_banding) finds steps.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum BandingMethod {
    /// Three times, from far to near. For clean pictures with much banding: `mdb_bilateral`.
    ThreePasses,
    /// In a blurred copy, by the bell curve with this standard deviation, from 0 to 64 samples.
    /// What the blur took is put back, so grain stays: `pfdeband`.
    BelowGrain(f32),
}

impl RemoveBandingSettings {
    /// For clean pictures with much banding. The default.
    #[must_use]
    pub fn three_passes() -> Self {
        Self {
            method: BandingMethod::ThreePasses,
            radius: 16,
            threshold: 260.0 / 257.0,
            chroma_threshold: 260.0 / 257.0,
            darker: 0.6,
            brighter: 0.6,
            softness: 3.0,
            seed: 0,
        }
    }

    /// Gentler, and it keeps fine grain. With these numbers it does nothing to 8-bit clips, as even
    /// one step is more than it allows.
    #[must_use]
    pub fn below_grain() -> Self {
        Self {
            method: BandingMethod::BelowGrain(0.5),
            threshold: 96.0 / 257.0,
            chroma_threshold: 96.0 / 257.0,
            darker: 0.3,
            brighter: 0.3,
            softness: 2.5,
            ..Self::three_passes()
        }
    }

    /// From far to near. Each looks at other random places.
    fn three(&self) -> [DebandSettings; 3] {
        let radius = self.radius as f32;
        [
            self.pass(radius * 4.0 / 3.0, 0.5, 0),
            self.pass(radius * 2.0 / 3.0, 1.0, 1),
            self.pass(radius / 3.0, 1.0, 2),
        ]
    }

    /// One pass, `strength` being a factor for the thresholds.
    fn pass(&self, radius: f32, strength: f32, number: u32) -> DebandSettings {
        let mut settings = DebandSettings::default();
        // `as` cuts off, after rounding.
        settings.radius = radius.round().max(1.0) as usize;
        settings.threshold = self.threshold * strength;
        settings.chroma_threshold = self.chroma_threshold * strength;
        settings.seed = self.seed.wrapping_add(number);
        settings
    }

    fn limit(&self) -> LimitChangeSettings {
        let mut settings = LimitChangeSettings::default();
        settings.darker = self.darker;
        settings.brighter = self.brighter;
        settings.softness = self.softness;
        settings
    }
}

impl Default for RemoveBandingSettings {
    fn default() -> Self {
        Self::three_passes()
    }
}

pub(crate) fn remove_banding(clip: Clip, settings: &RemoveBandingSettings) -> Result<Clip> {
    let deviation = match settings.method {
        BandingMethod::ThreePasses => 0.0,
        BandingMethod::BelowGrain(deviation) => deviation,
    };
    // `deband` and `blur` would name other settings, or half the number.
    for (argument, value, [least, most]) in [
        ("radius", settings.radius as f32, [1.0, MAX_RADIUS]),
        ("threshold", settings.threshold, [0.0, 128.0]),
        ("chroma_threshold", settings.chroma_threshold, [0.0, 128.0]),
        ("method", deviation, [0.0, 64.0]),
    ] {
        if !(least..=most).contains(&value) {
            return Err(Error::invalid_argument(
                NAME,
                argument,
                format!("it is {value}, but must be from {least} to {most}"),
            ));
        }
    }
    let mut limit = settings.limit();
    match settings.method {
        BandingMethod::ThreePasses => {
            let [first, second, third] = settings.three();
            let first = clip.clone().deband(&first)?;
            let last = first.clone().deband(&second)?.deband(&third)?;
            limit.guide = Some(first);
            last.limit_change(clip, &limit)
        }
        BandingMethod::BelowGrain(deviation) => {
            let blur = Blur::Gaussian(deviation);
            let blurred = clip.clone().blur(blur, blur)?;
            let smooth = blurred
                .clone()
                .deband(&settings.pass(settings.radius as f32, 1.0, 0))?;
            let smooth = smooth.limit_change(blurred.clone(), &limit)?;
            let grain = Formula::clip(0) - Formula::clip(1);
            let made = PlaneFormulas::all(grain + Formula::clip(2));
            clip.calculate([blurred, smooth], &made)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passes_are_those_of_the_original() {
        let mut settings = RemoveBandingSettings::three_passes();
        settings.threshold = 1.0;
        settings.chroma_threshold = 2.0;
        settings.seed = 7;
        let passes = settings.three();
        assert_eq!(
            passes.each_ref().map(|pass| pass.radius),
            [21, 11, 5],
            "4/3, 2/3 and 1/3"
        );
        assert_eq!(
            passes.each_ref().map(|pass| pass.threshold),
            [0.5, 1.0, 1.0],
            "Y"
        );
        assert_eq!(
            passes.each_ref().map(|pass| pass.chroma_threshold),
            [1.0, 2.0, 2.0],
            "U"
        );
        assert_eq!(passes.map(|pass| pass.seed), [7, 8, 9], "none has the same");
    }
}

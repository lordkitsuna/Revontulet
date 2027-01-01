//! Removing weak halos and noise by averaging samples that look alike.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::Enlarger;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_nl_means::NlMeansExt;
use revontulet_nl_means::NlMeansSettings;
use revontulet_nl_means::NlMeansWeighting;

use super::settings;
use crate::floats;
use crate::linear_light;

const NAME: &str = "vine_dehalo";

/// The kernel of Catmull and Rom.
const CATROM: ResizeKernel = ResizeKernel::bicubic(0.0, 0.5);

/// How [`vine_dehalo`](crate::ScriptsExt::vine_dehalo) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct VineDehaloSettings {
    /// How different samples may be and still be averaged, in steps of 8-bit video, from 0.1 to
    /// 128: at so much, one counts 37 % of an equal one. 16 by default.
    pub strength: f32,
    /// How much counts, from 0 to 1, what was cleaned at twice the size. That keeps a little more
    /// detail than cleaning at the size it has, which makes up the rest. 0.645 by default.
    pub enlarged_part: f32,
    /// What counts as detail, and so may change: what a blur with this standard deviation takes
    /// away, from 0.1 to 16 samples. 1 by default.
    pub blur: f32,
}

impl Default for VineDehaloSettings {
    fn default() -> Self {
        Self {
            strength: 16.0,
            enlarged_part: 0.645,
            blur: 1.0,
        }
    }
}

pub(crate) fn vine_dehalo(clip: Clip, settings: &VineDehaloSettings) -> Result<Clip> {
    settings::check(NAME, "strength", settings.strength, [0.1, 128.0])?;
    let part = settings.enlarged_part;
    settings::check(NAME, "enlarged_part", part, [0.0, 1.0])?;
    settings::check(NAME, "blur", settings.blur, [0.1, 16.0])?;
    settings::check_layout(NAME, &clip)?;
    let (width, height) = (clip.info().width, clip.info().height);
    let brightness = floats::of(clip.clone().plane(0)?)?;

    // One version is cleaned at the size it has, and one at twice that.
    let by_sample = alike(settings.strength, 0);
    let mut enlarge = EnlargeSettings::default();
    enlarge.doubler = Enlarger::Nnedi3(linear_light::strong_network());
    let detailed = brightness.clone().enlarge(&enlarge)?;
    let detailed = detailed.nl_means(&by_sample)?;
    let detailed = detailed.resize(width, height, CATROM)?;
    let plain = brightness.clone().nl_means(&by_sample)?;
    let [first, second] = [0, 1].map(Formula::clip);
    let both = &second + (&first - &second) * part;
    let cleaned = detailed.calculate([plain], &PlaneFormulas::all(both))?;

    // The coarse parts stay as they were.
    let blur = Blur::Gaussian(settings.blur);
    let coarse = brightness.clone().blur(blur, blur)?;
    let coarse_cleaned = cleaned.clone().blur(blur, blur)?;
    let detail = &first - &second + Formula::clip(2);
    let cleaned = cleaned.calculate([coarse_cleaned, coarse], &PlaneFormulas::all(detail))?;

    // What was taken away comes back where it repeats in patches that are alike.
    let removed = &first - &second;
    let removed = brightness.calculate([cleaned.clone()], &PlaneFormulas::all(removed))?;
    let mut by_patch = alike(refined(settings.strength), 4);
    by_patch.guide = Some(cleaned.clone());
    let repeated = removed.nl_means(&by_patch)?;
    let made = Formula::clip(1) + Formula::clip(2);
    clip.calculate([cleaned, repeated], &PlaneFormulas::first(made))
}

/// Averages samples within one frame whose patches of this size are alike.
fn alike(strength: f32, patch_radius: usize) -> NlMeansSettings {
    let mut settings = NlMeansSettings::default();
    settings.strength = strength;
    settings.frames = 0;
    settings.patch_radius = patch_radius;
    settings.weights = NlMeansWeighting::Gaussian;
    settings
}

/// The strength of the last step. The original does not say where its numbers are from.
fn refined(strength: f32) -> f32 {
    const FIXED_POINT: f32 = 18.880_335;
    const POWER: f32 = 0.586_245_37;
    FIXED_POINT * (strength / FIXED_POINT).powf(POWER)
}

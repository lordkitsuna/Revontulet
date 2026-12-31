//! Making the lines of drawings darker and thinner. After `fast_line_darken` of vs-jetpack (MIT),
//! which goes back to FastLineDarken by Vectrangle.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_filters::Shape;

use crate::floats;

const NAME: &str = "darken_lines";

/// More than numbers stored in floats are off, in steps of 8-bit video. Without it, a line exactly
/// at the threshold would count or not by chance.
const ROUNDING: f32 = 1e-3;

/// How [`darken_lines`](crate::ScriptsExt::darken_lines) works. Brightness is in steps of 8-bit video.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DarkenLinesSettings {
    /// How much darker lines get, as a share of how much darker they are than what is around them.
    /// From 0 to 10, 0.375 by default.
    pub strength: f32,
    /// The most that a line counts as darker than what is around it, from 0 to 255. Very dark lines
    /// gain no more than others this way. 42.5 by default.
    pub most_contrast: f32,
    /// Surroundings count as no brighter than this, so that grey lines on white stay grey. From 0 to
    /// 255, which switches this off. 191 by default, which is for limited range. For full range and
    /// floats, that is 204.
    pub brightest: f32,
    /// Lines that are at most this much darker than their surroundings stay as they are, from 0 to
    /// 255. 4 by default.
    pub threshold: f32,
    /// How much thinner lines get, from 0 to 10. What is left of them gets darker, too. 0 by default,
    /// 1.5 is a good start.
    pub thinning: f32,
}

impl Default for DarkenLinesSettings {
    fn default() -> Self {
        Self {
            strength: 0.375,
            most_contrast: 42.5,
            brightest: 191.0,
            threshold: 4.0,
            thinning: 0.0,
        }
    }
}

/// How much darker a line is than what is around it, as a number below 0. 0 where there is no line.
fn contrast(sample: &Formula, around: &Formula, settings: &DarkenLinesSettings) -> Formula {
    let around = around.min(settings.brightest);
    let is_line = around.is_above(sample + settings.threshold + ROUNDING);
    is_line.choose(sample - &around, 0.0)
}

pub(crate) fn darken_lines(clip: Clip, settings: &DarkenLinesSettings) -> Result<Clip> {
    for (argument, value, most) in [
        ("strength", settings.strength, 10.0),
        ("most_contrast", settings.most_contrast, 255.0),
        ("brightest", settings.brightest, 255.0),
        ("threshold", settings.threshold, 255.0),
        ("thinning", settings.thinning, 10.0),
    ] {
        if !(0.0..=most).contains(&value) {
            return Err(Error::InvalidArgument {
                filter: NAME,
                argument,
                reason: format!("it is {value}, but must be from 0 to {most}"),
            });
        }
    }
    let layout = clip.info().layout;
    if layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: NAME,
            found: layout,
        });
    }
    let brightness = clip.clone().plane(0)?;
    let [sample, around] = [0, 1].map(|clip| Formula::from(Read::clip(clip).plane(0)));
    let largest = brightness.clone().grow(1, Shape::Square)?;
    // In floats, as the most contrast need not be a whole number.
    let held = Formula::clip(2).min(Formula::clip(1) + settings.most_contrast);
    let held = floats::format_of(brightness.clone())?.calculate(
        [brightness.clone(), largest.clone()],
        &PlaneFormulas::all(held),
    )?;
    let without_lines = held.shrink(1, Shape::Square)?;
    if settings.thinning <= 0.0 {
        let darker = &sample + contrast(&sample, &around, settings) * settings.strength;
        return clip.calculate([without_lines], &PlaneFormulas::first(darker));
    }
    // The result has the format of clip 0, and has to be in floats.
    let contrast = contrast(&Formula::clip(1), &Formula::clip(0), settings);
    let contrast = without_lines.calculate([brightness], &PlaneFormulas::all(contrast))?;
    // White away from lines, and darker the closer to a strong one. Below black, thinning would
    // turn around and make lines brighter.
    let keeps = Formula::clip(0) * settings.thinning + 255.0;
    let keeps = contrast
        .clone()
        .shrink(1, Shape::Square)?
        .calculate([], &PlaneFormulas::all(keeps.clamp(0.0, 255.0)))?
        .blur(Blur::Mean(1), Blur::Mean(1))?;
    let [contrast_sample, keeps_share, largest_sample] =
        [1, 2, 3].map(|clip| Formula::from(Read::clip(clip).plane(0)));
    let darker = &sample + &contrast_sample * settings.strength;
    // Next to a line this is as bright as beyond it, and on the line darker than before.
    let thinner = largest_sample + contrast_sample * (settings.strength + 1.0);
    let mixed = &thinner + (darker - &thinner) * (keeps_share / 255.0);
    clip.calculate([contrast, keeps, largest], &PlaneFormulas::first(mixed))
}

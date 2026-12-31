//! Removing what is left of combing. After `vinverse` of vs-jetpack (MIT), whose idea is Didée's.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;

use crate::floats;

/// Far more than what rounding changes, and far less than what can be seen.
const ROUNDING: f32 = 0.001;

/// How [`vinverse`](crate::ScriptsExt::vinverse) works.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct VinverseSettings {
    /// How much of the detail that is lost with the combing is brought back, from 0 to 20. 2.7 by
    /// default.
    pub sharpness: f32,
    /// How much of a change is kept where the combing and the lost detail point to different sides,
    /// from 0 to 1. 0.25 by default.
    pub kept_if_unlike: f32,
    /// No sample changes by more than this many steps of 8-bit video, up to 255, which is the
    /// default.
    pub most_change: f32,
}

impl Default for VinverseSettings {
    fn default() -> Self {
        Self {
            sharpness: 2.7,
            kept_if_unlike: 0.25,
            most_change: 255.0,
        }
    }
}

impl VinverseSettings {
    fn check(&self) -> Result<()> {
        let numbers = [
            ("sharpness", self.sharpness, 20.0),
            ("kept_if_unlike", self.kept_if_unlike, 1.0),
            ("most_change", self.most_change, 255.0),
        ];
        for (argument, number, most) in numbers {
            if !(0.0..=most).contains(&number) {
                return Err(Error::InvalidArgument {
                    filter: "vinverse",
                    argument,
                    reason: format!("it is {number}, but must be from 0 to {most}"),
                });
            }
        }
        Ok(())
    }
}

pub(crate) fn vinverse(clip: Clip, settings: &VinverseSettings) -> Result<Clip> {
    settings.check()?;
    let calm = floats::format_of(clip.clone())?
        .calculate([clip.clone()], &PlaneFormulas::all(without_combing()))?;
    let [sample, calm_sample] = [0, 1].map(Formula::clip);
    let softer = Read::clip(1).weighted([[1.0], [2.0], [1.0]]) / 4.0;
    let lost = (&calm_sample - softer) * settings.sharpness;
    let combing = &sample - &calm_sample;
    // If both are as large, but point to different sides, the result depends on which one is taken.
    let smaller = lost
        .abs()
        .is_below(combing.abs() - ROUNDING)
        .choose(&lost, &combing);
    let is_unlike = (lost.is_above(0.0) & !combing.is_above(0.0))
        | (!lost.is_above(0.0) & combing.is_above(0.0));
    let kept = is_unlike.choose(&smaller * settings.kept_if_unlike, smaller);
    let least = &sample - settings.most_change;
    let most = sample + settings.most_change;
    let result = (calm_sample + kept).clamp(least, most);
    clip.calculate([calm], &PlaneFormulas::all(result))
}

/// Blurs down the columns, but brings back what a second blur finds in the difference too.
fn without_combing() -> Formula {
    let near = Read::clip(1).weighted([[1.0], [2.0], [1.0]]) / 4.0;
    let far = Read::clip(1).weighted([[1.0], [4.0], [6.0], [4.0], [1.0]]) / 16.0;
    let fine = Formula::clip(1) - &near;
    // The difference, blurred in the same way.
    let coarse = &near - far;
    let kept = Formula::from(0.0).clamp(fine.min(&coarse), fine.max(coarse));
    near + kept
}

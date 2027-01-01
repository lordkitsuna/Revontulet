//! Sharpening what the means along the motion have blurred.

use revontulet_api::Clip;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::MaskShape;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_motion::CompensateSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;

use super::own_rows;
use super::settings::QtgmcBackBlend;
use super::settings::QtgmcSettings;
use super::settings::QtgmcSharpenLimit;

/// How much wider the blur of [`back_blended`] is than that of sharpening.
const BACK_BLEND_SCALE: f32 = 2.0;

/// Both binomial blurs together weaken a change that is one sample wide by this much, taken as the
/// square root of the sum of the squares.
const THIN_BLURS: f32 = 0.320_217_2;

/// Sharpens, and limits that unless it is for later. `bobbed` is the clip before the means.
pub(super) fn sharpened(
    clip: Clip,
    bobbed: &Clip,
    motion: Option<&Motion>,
    settings: &QtgmcSettings,
) -> Result<Clip> {
    let mut sharp = thinned(unblurred(clip.clone(), settings)?, &clip, settings)?;
    let limits = settings.limit() != QtgmcSharpenLimit::Off && !settings.limits_last;
    let back_blend = settings.back_blend;
    let is_first = if limits {
        matches!(
            back_blend,
            QtgmcBackBlend::BeforeLimit | QtgmcBackBlend::Both
        )
    } else {
        back_blend != QtgmcBackBlend::Off
    };
    if is_first {
        sharp = back_blended(sharp, &clip, settings)?;
    }
    if limits {
        sharp = limited(sharp, bobbed, motion, settings)?;
        if matches!(
            back_blend,
            QtgmcBackBlend::AfterLimit | QtgmcBackBlend::Both
        ) {
            sharp = back_blended(sharp, &clip, settings)?;
        }
    }
    Ok(sharp)
}

fn is_on(settings: &QtgmcSettings) -> bool {
    settings.sharpness() > 0.0 && settings.blur() > 0.0
}

fn unblurred(clip: Clip, settings: &QtgmcSettings) -> Result<Clip> {
    if !is_on(settings) {
        return Ok(clip);
    }
    let mut soft = clip.clone();
    if let Some(margin) = settings.sharpness_margin {
        let [above, own, below] =
            [-1, 0, 1].map(|down| Formula::from(SampleRead::clip(0).shifted(0, down)));
        let least = above.min(&own).min(&below);
        let most = above.max(&own).max(&below);
        let middle = (least + most) * 0.5;
        let held = own.clamp(&middle - margin, &middle + margin);
        soft = soft.calculate([], &PlaneFormulas::all(held))?;
    }
    let blur = Blur::Gaussian(settings.blur());
    let soft = soft.blur(blur, blur)?;
    let own = Formula::clip(0);
    let sharp = &own + (&own - Formula::clip(1)) * settings.sharpness();
    clip.calculate([soft], &PlaneFormulas::all(sharp))
}

/// `sharp` was made from `clip`.
fn thinned(sharp: Clip, clip: &Clip, settings: &QtgmcSettings) -> Result<Clip> {
    if settings.thinning == 0.0 {
        return Ok(sharp);
    }
    // How far horizontal edges stand out.
    let edges = own_rows::median_of(SampleRead::clip(0)) - Formula::clip(0) + 128.0;
    let edges = clip.clone().calculate([], &PlaneFormulas::all(edges))?;
    let across = SampleRead::clip(0).weighted([[1.0, 2.0, 1.0]]) / 4.0;
    let across = edges.calculate([], &PlaneFormulas::all(across))?;
    let around = SampleRead::clip(0).weighted([[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]]);
    let around = PlaneFormulas::all(around / 16.0);
    let around = across.clone().calculate([], &around)?;
    let [around_change, change] = [1, 2].map(|clip| Formula::clip(clip) - 128.0);
    let is_edge = around_change.abs().is_above(change.abs());
    let thinner = is_edge.choose(around_change * (settings.thinning / THIN_BLURS), 0.0);
    let formula = Formula::clip(0) + thinner;
    sharp.calculate([around, across], &PlaneFormulas::all(formula))
}

/// Takes back what sharpening did to things that are wide.
fn back_blended(sharp: Clip, clip: &Clip, settings: &QtgmcSettings) -> Result<Clip> {
    if !is_on(settings) {
        return Ok(sharp);
    }
    let change = PlaneFormulas::all(Formula::clip(1) - Formula::clip(0) + 128.0);
    let change = sharp.clone().calculate([clip.clone()], &change)?;
    let blur = Blur::Gaussian(settings.blur() * BACK_BLEND_SCALE);
    let change = change.blur(blur, blur)?;
    let formula = Formula::clip(0) + Formula::clip(1) - 128.0;
    sharp.calculate([change], &PlaneFormulas::all(formula))
}

/// Holds samples to those around them, or at their place in other frames, in `bobbed`.
pub(super) fn limited(
    clip: Clip,
    bobbed: &Clip,
    motion: Option<&Motion>,
    settings: &QtgmcSettings,
) -> Result<Clip> {
    let radius = settings.limit_radius;
    let margin = settings.limit_margin;
    match (settings.limit(), motion) {
        (QtgmcSharpenLimit::Around, _) => {
            let least = bobbed.clone().shrink(radius, MaskShape::Square)?;
            let most = bobbed.clone().grow(radius, MaskShape::Square)?;
            let held = Formula::clip(0).clamp(Formula::clip(1) - margin, Formula::clip(2) + margin);
            clip.calculate([least, most], &PlaneFormulas::all(held))
        }
        (QtgmcSharpenLimit::OverTime, Some(motion)) => {
            let mut others = vec![bobbed.clone()];
            for distance in 1..=radius.cast_signed() {
                for offset in [-distance, distance] {
                    let mut compensate = CompensateSettings::default();
                    compensate.offset = offset;
                    others.push(bobbed.clone().compensate(motion, &compensate)?);
                }
            }
            let (mut least, mut most) = (Formula::clip(1), Formula::clip(1));
            for other in 2..=others.len() {
                least = least.min(Formula::clip(other));
                most = most.max(Formula::clip(other));
            }
            let held = Formula::clip(0).clamp(least - margin, most + margin);
            clip.calculate(others, &PlaneFormulas::all(held))
        }
        (QtgmcSharpenLimit::Off | QtgmcSharpenLimit::OverTime, _) => Ok(clip),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::painted;

    fn line(_: usize, y: usize) -> f32 {
        if y == 15 { 160.0 } else { 80.0 }
    }

    #[test]
    fn a_smaller_margin_makes_edges_stronger() -> Result<()> {
        let mut before = 140.0;
        for margin in [None, Some(5.0), Some(1.0), Some(0.0)] {
            let settings = QtgmcSettings {
                sharpness_margin: margin,
                ..QtgmcSettings::default()
            };
            let edge = painted::rows(1, |_, y| if y < 15 { 100.0 } else { 140.0 });
            let sharp = unblurred(edge, &settings)?;
            let found = painted::column(&sharp, 0)[15];
            assert!(found > before + 0.01, "{margin:?}: {found}, {before}");
            before = found;
        }
        Ok(())
    }

    #[test]
    fn thinning_makes_lines_thinner() -> Result<()> {
        // Three rows, of which the outer ones are weaker.
        let clip = painted::rows(1, |_, y| match y {
            15 => 160.0,
            14 | 16 => 110.0,
            _ => 80.0,
        });
        let weight = |clip: &Clip| {
            let column = painted::column(clip, 0);
            column.iter().map(|sample| sample - 80.0).sum::<f32>()
        };
        let mut settings = QtgmcSettings::default();
        let same = thinned(clip.clone(), &clip, &settings)?;
        settings.thinning = 0.5;
        let thin = thinned(clip.clone(), &clip, &settings)?;
        assert!((weight(&same) - 140.0).abs() < 0.1, "{}", weight(&same));
        assert!(weight(&thin) < 130.0, "{}", weight(&thin));
        Ok(())
    }

    #[test]
    fn wide_changes_are_taken_back() -> Result<()> {
        let clip = painted::rows(1, |_, _| 80.0);
        let settings = QtgmcSettings::default();
        let wide = back_blended(painted::rows(1, |_, _| 100.0), &clip, &settings)?;
        painted::check_column(&wide, 0, |_| 80.0);
        let thin = back_blended(painted::rows(1, line), &clip, &settings)?;
        let left = painted::column(&thin, 0)[15];
        assert!((130.0..155.0).contains(&left), "{left} of 160");
        Ok(())
    }

    #[test]
    fn samples_are_held_to_those_around() -> Result<()> {
        let settings = QtgmcSettings {
            limit: Some(QtgmcSharpenLimit::Around),
            limit_margin: 2.0,
            ..QtgmcSettings::default()
        };
        let bobbed = painted::rows(1, line);
        for (sample, expected) in [(250.0, [82.0, 162.0]), (10.0, [78.0, 78.0])] {
            let clip = painted::rows(1, move |_, _| sample);
            let made = limited(clip, &bobbed, None, &settings)?;
            painted::check_column(&made, 0, |y| expected[usize::from((14..=16).contains(&y))]);
        }
        Ok(())
    }

    #[test]
    fn samples_are_held_to_those_of_other_frames() -> Result<()> {
        let samples = [90.0, 94.0, 92.0, 91.0, 97.0];
        let bobbed = painted::rows(5, move |n, _| samples[n]);
        let mut search = revontulet_motion::MotionSearchSettings::default();
        search.frames = 2;
        let motion = bobbed.clone().find_motion(&search)?;
        for (radius, expected) in [(1, [94.0, 91.0]), (2, [97.0, 90.0])] {
            let settings = QtgmcSettings {
                limit_radius: radius,
                ..QtgmcSettings::default()
            };
            for (sample, expected) in [250.0, 10.0].into_iter().zip(expected) {
                let clip = painted::rows(5, move |_, _| sample);
                let made = limited(clip, &bobbed, Some(&motion), &settings)?;
                painted::check_column(&made, 2, |_| expected);
            }
        }
        Ok(())
    }
}

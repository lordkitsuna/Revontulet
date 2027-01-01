//! What QTGMC does with noise: the means along the motion take some of it away with the shimmer. Here
//! it is found before that, so that it can come back.
//!
//! Noise is held as a difference from 128, as the formulas count.

use std::f32::consts::PI;

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_fields::FieldsExt;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_frequency::FrequencyExt;
use revontulet_grain::GrainExt;
use revontulet_grain::GrainSettings;
use revontulet_motion::CompensateSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;

use super::own_rows;
use super::search;
use super::settings::QtgmcNoise;
use super::settings::QtgmcNoiseRows;
use crate::along_motion;

/// The standard deviation of new noise, as a part of the way between two limits. The limits are 3
/// of them from the middle.
const SPREAD: f32 = 1.0 / 6.0;

/// A frame for each field, whose rows are there twice. The own rows are where they belong.
pub(super) fn doubled(source: &Clip, order: FieldOrder) -> Result<Clip> {
    let fields = source.clone().separate_fields(order)?;
    let frames = fields.clone().interleave([fields])?.weave_fields(order)?;
    Ok(frames.set_field_order(FieldOrder::Progressive))
}

/// `draft` without noise.
pub(super) fn cleaned(draft: &Clip, motion: Option<&Motion>, noise: &QtgmcNoise) -> Result<Clip> {
    let frames = noise.denoiser.frames;
    match motion {
        Some(motion) if noise.is_along_motion && frames > 0 => {
            let denoise = |clip: Clip| clip.dfttest(&noise.denoiser);
            along_motion::filter_along_motion(draft.clone(), motion, frames, denoise)
        }
        _ => draft.clone().dfttest(&noise.denoiser),
    }
}

/// The noise that `cleaned` lacks.
pub(super) fn difference(draft: Clip, cleaned: Clip) -> Result<Clip> {
    let difference = Formula::clip(0) - Formula::clip(1) + 128.0;
    draft.calculate([cleaned], &PlaneFormulas::all(difference))
}

/// The noise of all rows of each frame, from that of its own ones.
pub(super) fn in_all_rows(own: Clip, order: FieldOrder, settings: &QtgmcNoise) -> Result<Clip> {
    match settings.rows {
        QtgmcNoiseRows::Generated => generated(own, order),
        QtgmcNoiseRows::FromNextField => {
            let next = Formula::from(SampleRead::clip(0).later(1));
            let woven = own_rows::is_own(order).choose(Formula::clip(0), next);
            own.calculate([], &PlaneFormulas::all(woven))
        }
        QtgmcNoiseRows::Interpolated => search::draft(&own, order),
    }
}

/// Fills the missing rows with new noise, which stays between the smallest and the largest sample
/// of the own rows around.
fn generated(own: Clip, order: FieldOrder) -> Result<Clip> {
    let along = |pick: fn(Formula, Formula) -> Formula| {
        let near =
            [-2, -1, 0, 1, 2].map(|right| Formula::from(SampleRead::clip(0).shifted(right, 0)));
        let formula = near.into_iter().reduce(pick).expect("five samples");
        own.clone().calculate([], &PlaneFormulas::all(formula))
    };
    let across = |clip: usize, pick: fn(Formula, Formula) -> Formula| {
        let near =
            [-3, -1, 1, 3].map(|down| Formula::from(SampleRead::clip(clip).shifted(0, down)));
        near.into_iter().reduce(pick).expect("four rows")
    };
    let smallest = along(|a, b| a.min(b))?;
    let largest = along(|a, b| a.max(b))?;

    let mut grain = GrainSettings::default();
    grain.strength = 255.0 * SPREAD;
    grain.chroma_strength = 255.0 * SPREAD;
    let flat = PlaneFormulas::all(Formula::from(128.0));
    let grain = own.clone().calculate([], &flat)?.add_grain(&grain)?;

    let smallest_near = across(1, |a, b| a.min(b));
    let largest_near = across(2, |a, b| a.max(b));
    let part = (Formula::clip(3) - 128.0) / 255.0 + 0.5;
    let new = &smallest_near + (largest_near - &smallest_near) * part.clamp(0.0, 1.0);
    let formula = own_rows::is_own(order).choose(Formula::clip(0), new);
    own.calculate([smallest, largest, grain], &PlaneFormulas::all(formula))
}

/// Mixes noise with that of the next frame, moved along, so it changes less over time. Only if
/// the settings say so.
pub(super) fn steadied(
    noise: Clip,
    motion: Option<&Motion>,
    settings: &QtgmcNoise,
) -> Result<Clip> {
    let Some(motion) = motion.filter(|_| settings.is_steady) else {
        return Ok(noise);
    };
    let mut next = CompensateSettings::default();
    next.offset = 1;
    let next = noise.clone().compensate(motion, &next)?;
    // The mean of two would be weaker noise. This much of the way from there to the stronger one
    // keeps the variance.
    let weight = PI / (PI.hypot(2.0) + 2.0);
    let [own, next_sample] = [0, 1].map(Formula::clip);
    let mean = (&own + &next_sample) / 2.0;
    let is_own_stronger = (&own - 128.0).abs().is_above((&next_sample - 128.0).abs());
    let stronger = is_own_stronger.choose(own, next_sample);
    let mixed = &mean + (stronger - &mean) * weight;
    noise.calculate([next], &PlaneFormulas::all(mixed))
}

/// `clip` with a part of the noise.
pub(super) fn with_noise(clip: Clip, noise: Option<&Clip>, part: f32) -> Result<Clip> {
    let Some(noise) = noise.filter(|_| part > 0.0) else {
        return Ok(clip);
    };
    let formula = Formula::clip(0) + (Formula::clip(1) - 128.0) * part;
    clip.calculate([noise.clone()], &PlaneFormulas::all(formula))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::painted;

    /// Noise of the own rows is `80 + row` in the first frame and `160 - row` in the second.
    fn uneven(n: usize, y: usize) -> f32 {
        if n == 0 {
            80.0 + y as f32
        } else {
            160.0 - y as f32
        }
    }

    fn noise_of(order: FieldOrder, rows: QtgmcNoiseRows) -> Result<Clip> {
        let settings = QtgmcNoise {
            rows,
            ..QtgmcNoise::default()
        };
        // The difference is only right in the own rows.
        let first = usize::from(order == FieldOrder::BottomFirst);
        let draft = painted::rows(2, move |n, y| {
            let is_own = (y + n + first) % 2 == 0;
            if is_own { uneven(n, y) } else { 128.0 }
        });
        let own = difference(draft, painted::rows(2, |_, _| 128.0))?;
        in_all_rows(own, order, &settings)
    }

    #[test]
    fn own_rows_keep_their_noise() -> Result<()> {
        for (order, first) in [(FieldOrder::TopFirst, 0), (FieldOrder::BottomFirst, 1)] {
            for rows in [
                QtgmcNoiseRows::Generated,
                QtgmcNoiseRows::FromNextField,
                QtgmcNoiseRows::Interpolated,
            ] {
                let noise = noise_of(order, rows)?;
                for n in 0..2 {
                    let column = painted::column(&noise, n);
                    for y in (0..painted::HEIGHT).filter(|y| (y + n + first) % 2 == 0) {
                        let (found, expected) = (column[y], uneven(n, y));
                        let is_equal = (found - expected).abs() < 0.02;
                        assert!(is_equal, "{rows:?}, {n}, {y}: {found}, {expected}");
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn missing_rows_come_from_the_next_field() -> Result<()> {
        let noise = noise_of(FieldOrder::TopFirst, QtgmcNoiseRows::FromNextField)?;
        painted::check_column(&noise, 0, |y| uneven(y % 2, y));
        Ok(())
    }

    #[test]
    fn missing_rows_lie_between_those_around() -> Result<()> {
        let noise = noise_of(FieldOrder::TopFirst, QtgmcNoiseRows::Interpolated)?;
        let column = painted::column(&noise, 0);
        for (y, found) in column.iter().enumerate().take(28).skip(4) {
            assert!((found - uneven(0, y)).abs() < 0.02, "{y}: {found}");
        }
        Ok(())
    }

    #[test]
    fn new_noise_stays_within_that_around() -> Result<()> {
        let noise = noise_of(FieldOrder::TopFirst, QtgmcNoiseRows::Generated)?;
        let frame = revontulet_testkit::render_frame(&noise, 0)?;
        let mut rests = Vec::new();
        for (y, row) in frame.rows::<f32>(0)?.enumerate() {
            if (3..29).contains(&y) && y % 2 == 1 {
                rests.extend(row.iter().map(|at| at * 255.0 - uneven(0, y)));
            }
        }
        // The rows around go from 3 less to 3 more.
        assert!(rests.iter().all(|rest| rest.abs() < 3.02), "{rests:?}");
        let count = rests.len() as f32;
        let mean = rests.iter().sum::<f32>() / count;
        let variance = rests.iter().map(|rest| rest * rest).sum::<f32>() / count;
        assert!(mean.abs() < 0.2, "{mean}");
        assert!((0.8..1.2).contains(&variance.sqrt()), "{variance}");
        Ok(())
    }

    #[test]
    fn steady_noise_leans_to_the_stronger() -> Result<()> {
        let still = painted::rows(3, |_, _| 100.0);
        let motion = still.find_motion(&revontulet_motion::MotionSearchSettings::default())?;
        for [own, next] in [[120.0, 132.0], [126.0, 140.0]] {
            let noise = painted::rows(3, move |n, _| if n == 0 { own } else { next });
            let steady = steadied(noise, Some(&motion), &QtgmcNoise::default())?;
            // pi / (sqrt(pi^2 + 4) + 2)
            let stronger = if own == 120.0 { own } else { next };
            let mean = (own + next) / 2.0;
            painted::check_column(&steady, 0, |_| mean + (stronger - mean) * 0.548_83);
        }
        Ok(())
    }

    #[test]
    fn the_motion_is_known_as_far_as_noise_needs_it() {
        let settings = QtgmcNoise::default();
        assert_eq!(settings.motion_frames(), 2);
        let mut steady = QtgmcNoise {
            is_along_motion: false,
            ..settings
        };
        assert_eq!(steady.motion_frames(), 1);
        steady.is_steady = false;
        assert_eq!(steady.motion_frames(), 0);
    }

    #[test]
    fn a_part_comes_back() -> Result<()> {
        let clip = painted::rows(1, |_, _| 100.0);
        let noise = painted::rows(1, |_, y| 120.0 + y as f32);
        let made = with_noise(clip, Some(&noise), 0.25)?;
        painted::check_column(&made, 0, |y| 98.0 + y as f32 / 4.0);
        Ok(())
    }

    #[test]
    fn doubled_fields_are_in_their_place() -> Result<()> {
        for (order, first) in [(FieldOrder::TopFirst, 0), (FieldOrder::BottomFirst, 1)] {
            let made = doubled(&painted::rows(2, |n, y| (50 * n + y) as f32), order)?;
            for n in 0..4 {
                let parity = (n + first) % 2;
                painted::check_column(&made, n, |y| (50 * (n / 2) + y / 2 * 2 + parity) as f32);
            }
        }
        Ok(())
    }
}

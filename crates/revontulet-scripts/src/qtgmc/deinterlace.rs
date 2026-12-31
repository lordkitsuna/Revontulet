//! The steps of QTGMC in their order.

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Rows;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_motion::DegrainSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;

use super::noise;
use super::own_rows;
use super::search;
use super::settings;
use super::settings::Lossless;
use super::settings::QtgmcNoise;
use super::settings::QtgmcSettings;
use super::settings::SharpenLimit;
use super::settings::SourceMatch;
use super::sharpen;
use super::shimmer;

/// How alike the errors of frames in a row are taken to be, from 0 to 1.
const SIMILARITY: f32 = 0.5;

/// How much to sharpen before looking for what is still missing.
const ENHANCEMENT: f32 = 0.5;

/// How many frames before and after to use for what is still missing.
const REFINED_FRAMES: usize = 1;

/// Binomial weights by distance, as parts of the weight in the middle.
fn shares(frames: usize) -> [f32; 6] {
    let mut shares = [0.0; 6];
    let mut share = 1.0;
    for (distance, next) in shares.iter_mut().enumerate().take(frames) {
        share *= (frames - distance) as f32 / (frames + distance + 1) as f32;
        *next = share;
    }
    shares
}

/// What a binomial mean has to be corrected by to match the source.
fn correction(frames: usize) -> f32 {
    // The weight in the middle, if errors were not alike at all.
    let mut middle = 1.0;
    for step in 1..=2 * frames {
        middle *= 0.5;
        if step <= frames {
            middle *= (frames + step) as f32 / step as f32;
        }
    }
    1.0 / (middle + SIMILARITY * (1.0 - middle))
}

struct Deinterlacer<'settings> {
    order: FieldOrder,
    settings: &'settings QtgmcSettings,
    /// `None` if no step needs it.
    motion: Option<Motion>,
    /// `None` if none is to come back.
    noise: Option<Clip>,
}

pub(crate) fn qtgmc(clip: Clip, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
    settings.validate()?;
    if !matches!(order, FieldOrder::TopFirst | FieldOrder::BottomFirst) {
        let reason = format!("it is {order:?}, but has to be `TopFirst` or `BottomFirst`");
        return Err(settings::invalid("order", reason));
    }
    let source = clip.set_field_order(order);
    let limit_frames = match settings.limit() {
        SharpenLimit::OverTime => settings.limit_radius,
        SharpenLimit::Off | SharpenLimit::Around => 0,
    };
    let noise_frames = settings.noise.as_ref().map_or(0, QtgmcNoise::motion_frames);
    let frames = [settings.smooth_frames, settings.final_frames, noise_frames];
    let frames = frames.into_iter().fold(limit_frames, usize::max);
    let draft = search::draft(&noise::doubled(&source, order)?, order)?;
    let motion = match frames {
        0 => None,
        frames => Some(search::motion(draft.clone(), settings.range, frames)?),
    };
    let (mut source, mut noise) = (source, None);
    if let Some(settings) = &settings.noise {
        let motion = motion.as_ref();
        let cleaned = noise::cleaned(&draft, motion, settings)?;
        if settings.cleans_source {
            let fields = own_rows::interlaced(cleaned.clone(), order)?;
            // The frames keep what those of the source state, such as their times.
            source = source.calculate([fields], &PlaneFormulas::all(Formula::clip(1)))?;
        }
        if settings.is_given_back() {
            noise = Some(noise::found(draft, cleaned, order, motion, settings)?);
        }
    }
    let bobbed = bob(source.clone(), order, settings)?;
    let deinterlacer = Deinterlacer {
        order,
        settings,
        motion,
        noise,
    };
    deinterlacer.run(&source, bobbed)
}

/// Fills in the missing rows of each field. The own rows stay as they are.
fn bob(clip: Clip, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
    let mut interpolation = settings.interpolation.clone();
    interpolation.rows = Rows::Deinterlaced {
        order,
        both_fields: true,
    };
    clip.nnedi3(&interpolation)
}

impl Deinterlacer<'_> {
    fn run(&self, source: &Clip, bobbed: Clip) -> Result<Clip> {
        let settings = self.settings;
        let mut made = self.binomial_mean(bobbed.clone(), settings.smooth_frames)?;
        if settings.source_match != SourceMatch::Off {
            made = self.matched(source, made)?;
        }
        if settings.lossless == Lossless::BeforeSharpening && settings.smooth_frames > 0 {
            made = self.lossless(made, &bobbed)?;
        }
        made = sharpen::sharpened(made, &bobbed, self.motion.as_ref(), settings)?;
        let part = |part: fn(&QtgmcNoise) -> f32| settings.noise.as_ref().map_or(0.0, part);
        let noise = self.noise.as_ref();
        made = noise::with_noise(made, noise, part(|noise| noise.part_before_last_mean))?;
        if let Some(motion) = &self.motion
            && settings.final_frames > 0
        {
            let mut mean = DegrainSettings::default();
            mean.frames = settings.final_frames;
            mean.strength = [settings.final_strength; 3];
            made = made.degrain(motion, &mean)?;
        }
        made = shimmer::only_thin(made, &bobbed)?;
        if settings.limits_last {
            made = sharpen::limited(made, &bobbed, self.motion.as_ref(), settings)?;
        }
        // Otherwise the rows of the source are still there.
        let is_changed =
            settings.smooth_frames > 0 || settings.final_frames > 0 || settings.thinning > 0.0;
        if settings.lossless == Lossless::AtTheEnd && is_changed {
            made = self.lossless(made, &bobbed)?;
        }
        let noisy = noise::with_noise(made.clone(), noise, part(|noise| noise.part_at_the_end))?;
        let is_cleaned = settings
            .noise
            .as_ref()
            .is_some_and(|noise| noise.cleans_source);
        if settings.lossless == Lossless::AtTheEnd && !is_cleaned {
            // These rows still have all their noise.
            return own_rows::with_own(noisy, &made, self.order);
        }
        Ok(noisy)
    }

    fn binomial_mean(&self, clip: Clip, frames: usize) -> Result<Clip> {
        let Some(motion) = self.motion.as_ref().filter(|_| frames > 0) else {
            return Ok(clip);
        };
        let mut mean = DegrainSettings::default();
        mean.frames = frames;
        mean.strength = [self.settings.smooth_strength; 3];
        mean.shares = shares(frames);
        clip.degrain(motion, &mean)
    }

    fn lossless(&self, made: Clip, bobbed: &Clip) -> Result<Clip> {
        let woven = own_rows::with_own(made, bobbed, self.order)?;
        own_rows::without_combs(woven, self.order)
    }

    /// `made` is the first mean. Changes the source by what that lost, and begins anew.
    fn matched(&self, source: &Clip, made: Clip) -> Result<Clip> {
        let frames = self.settings.smooth_frames;
        let fields = own_rows::interlaced(made, self.order)?;
        let adjusted = corrected(source.clone(), fields, frames)?;
        let bobbed = bob(adjusted, self.order, self.settings)?;
        let matched = self.binomial_mean(bobbed, frames)?;
        if self.settings.source_match == SourceMatch::Once {
            return Ok(matched);
        }
        let soft = Read::clip(0).weighted([[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]]);
        let own = Formula::clip(0);
        let sharp = &own + (&own - soft / 16.0) * ENHANCEMENT;
        let sharp = matched.calculate([], &PlaneFormulas::all(sharp))?;

        let fields = own_rows::interlaced(sharp.clone(), self.order)?;
        let missing = PlaneFormulas::all(Formula::clip(0) - Formula::clip(1) + 128.0);
        let missing = source.clone().calculate([fields], &missing)?;
        let missing = bob(missing, self.order, self.settings)?;
        let mut found = self.binomial_mean(missing.clone(), REFINED_FRAMES)?;
        if self.settings.source_match == SourceMatch::ThreeTimes {
            let adjusted = corrected(missing, found, REFINED_FRAMES)?;
            found = self.binomial_mean(adjusted, REFINED_FRAMES)?;
        }
        let sum = Formula::clip(0) + Formula::clip(1) - 128.0;
        sharp.calculate([found], &PlaneFormulas::all(sum))
    }
}

/// `clip` with more of what a mean over so many frames has lost.
fn corrected(clip: Clip, mean: Clip, frames: usize) -> Result<Clip> {
    let own = Formula::clip(0);
    let formula = &own + (&own - Formula::clip(1)) * correction(frames);
    clip.calculate([mean], &PlaneFormulas::all(formula))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::painted;

    #[test]
    fn weights_are_binomial() {
        let equal = |found: &[f32], expected: &[f32]| {
            for (found, expected) in found.iter().zip(expected) {
                assert!((found - expected).abs() < 1e-6, "{found}, {expected}");
            }
        };
        equal(&shares(0), &[0.0; 6]);
        equal(&shares(1), &[1.0 / 2.0, 0.0, 0.0]);
        equal(&shares(2), &[4.0 / 6.0, 1.0 / 6.0, 0.0]);
        equal(&shares(3), &[15.0 / 20.0, 6.0 / 20.0, 1.0 / 20.0, 0.0]);
        // The original's: `2^(2t-1) / (c + (2^(2t-1) - c) / 2)`, with `c` ways to choose `t` of
        // `2t - 1`.
        equal(&[correction(1)], &[2.0 / 1.5]);
        equal(&[correction(2)], &[8.0 / 5.5]);
        equal(&[correction(3)], &[32.0 / 21.0]);
    }

    #[test]
    fn what_a_mean_lost_is_added() -> Result<()> {
        let clip = painted::rows(1, |_, _| 100.0);
        let made = corrected(clip, painted::rows(1, |_, _| 90.0), 2)?;
        painted::check_column(&made, 0, |_| 100.0 + 10.0 * 8.0 / 5.5);
        Ok(())
    }

    #[test]
    fn the_first_mean_is_binomial() -> Result<()> {
        // 1 is 64 of the strength, as that counts 64 samples.
        let clip = painted::rows(5, |n, _| if n == 2 { 104.0 } else { 102.0 });
        let mut search = revontulet_motion::SearchSettings::default();
        search.frames = 2;
        let settings = QtgmcSettings::default();
        let deinterlacer = Deinterlacer {
            order: FieldOrder::TopFirst,
            settings: &settings,
            motion: Some(clip.clone().find_motion(&search)?),
            noise: None,
        };
        let made = deinterlacer.binomial_mean(clip, 2)?;
        let found = painted::column(&made, 2)[9];
        // The search counts floats in limited range, so 2 steps are a bit less there.
        let expected = [2.0_f32, 2.0 * 219.0 / 255.0].map(|steps| {
            let part = (steps * 64.0 / 320.0).powi(2);
            let weight = (1.0 - part) / (1.0 + part);
            let others = 2.0 * weight * (4.0 / 6.0 + 1.0 / 6.0);
            (104.0 + 102.0 * others) / (1.0 + others)
        });
        assert!(
            (expected[1] - 0.02..=expected[0] + 0.02).contains(&found),
            "{found}, {expected:?}"
        );
        Ok(())
    }
}

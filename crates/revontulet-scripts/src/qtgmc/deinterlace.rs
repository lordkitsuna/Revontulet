//! The steps of QTGMC in their order.

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::FilledRows;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_motion::DegrainSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionMaskKind;
use revontulet_motion::MotionMaskSettings;

use super::noise;
use super::own_rows;
use super::search;
use super::settings;
use super::settings::QtgmcLossless;
use super::settings::QtgmcNoise;
use super::settings::QtgmcSettings;
use super::settings::QtgmcSharpenLimit;
use super::settings::QtgmcSourceMatch;
use super::settings::RepairDeinterlacedSettings;
use super::sharpen;
use super::shimmer;
use crate::missing_frames;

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

/// What the frames are like, and so where the frames without smoothing come from.
#[derive(Clone, Copy, Debug)]
enum Work {
    /// They hold two fields, and each field becomes a frame.
    Deinterlace(FieldOrder),
    /// Each was made of one field, and not well. The rows of the other one are made anew.
    Repair {
        order: FieldOrder,
        /// See [`RepairDeinterlacedSettings::difference`].
        difference: f32,
    },
    /// They are full frames that shimmer. No row is better than another.
    RemoveShimmer,
}

impl Work {
    fn name(self) -> &'static str {
        match self {
            Self::Deinterlace(_) => "qtgmc",
            Self::Repair { .. } => "repair_deinterlaced",
            Self::RemoveShimmer => "remove_shimmer",
        }
    }

    fn order(self) -> Option<FieldOrder> {
        match self {
            Self::Deinterlace(order) | Self::Repair { order, .. } => Some(order),
            Self::RemoveShimmer => None,
        }
    }
}

struct Deinterlacer<'settings> {
    /// `None` if frames have no rows of their own.
    order: Option<FieldOrder>,
    settings: &'settings QtgmcSettings,
    /// `None` if no step needs it.
    motion: Option<Motion>,
    /// `None` if none is to come back.
    noise: Option<Clip>,
}

pub(crate) fn qtgmc(clip: Clip, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
    made(clip, Work::Deinterlace(order), settings)
}

pub(crate) fn repair_deinterlaced(
    clip: Clip,
    order: FieldOrder,
    settings: &RepairDeinterlacedSettings,
) -> Result<Clip> {
    let difference = settings.difference;
    let work = Work::Repair { order, difference };
    settings.validate(work.name())?;
    settings.qtgmc.refuse_noise_rows(work.name())?;
    made(clip, work, &settings.qtgmc)
}

pub(crate) fn remove_shimmer(clip: Clip, settings: &QtgmcSettings) -> Result<Clip> {
    let work = Work::RemoveShimmer;
    settings.refuse_noise_rows(work.name())?;
    if settings.lossless != QtgmcLossless::Off {
        let reason = "no row is better than another here: leave it `Off`".to_owned();
        return Err(settings::invalid(work.name(), "lossless", reason));
    }
    made(clip, work, settings)
}

fn made(clip: Clip, work: Work, settings: &QtgmcSettings) -> Result<Clip> {
    let name = work.name();
    settings.validate(name)?;
    missing_frames::refuse_rgb(name, &clip)?;
    if let Some(order) = work.order()
        && !matches!(order, FieldOrder::TopFirst | FieldOrder::BottomFirst)
    {
        let reason = format!("it is {order:?}, but has to be `TopFirst` or `BottomFirst`");
        return Err(settings::invalid(name, "order", reason));
    }
    match work {
        Work::Deinterlace(order) => processed(clip.set_field_order(order), work, settings),
        Work::Repair { .. } => {
            let clip = clip.set_field_order(FieldOrder::Progressive);
            let count = clip.info().frame_count;
            // Two frames give the fields of one, so there has to be an even number.
            let even = if count % 2 == 1 {
                // The one before the last shows the same field as one after it would.
                let after = count.saturating_sub(2);
                clip.clone().splice([clip.clone().trim(after..=after)?])?
            } else {
                clip.clone()
            };
            let made = processed(even, work, settings)?.trim(..count)?;
            // The frames keep what those of the source state, such as their times.
            clip.calculate([made], &PlaneFormulas::all(Formula::clip(1)))
        }
        Work::RemoveShimmer => processed(clip, work, settings),
    }
}

fn processed(source: Clip, work: Work, settings: &QtgmcSettings) -> Result<Clip> {
    let limit_frames = match settings.limit() {
        QtgmcSharpenLimit::OverTime => settings.limit_radius,
        QtgmcSharpenLimit::Off | QtgmcSharpenLimit::Around => 0,
    };
    let noise_frames = settings.noise.as_ref().map_or(0, QtgmcNoise::motion_frames);
    let masks = matches!(work, Work::Repair { difference, .. } if difference > 0.0);
    let frames = [
        settings.smooth_frames,
        settings.final_frames,
        noise_frames,
        usize::from(masks),
    ];
    let frames = frames.into_iter().fold(limit_frames, usize::max);
    let draft = match work {
        Work::Deinterlace(order) => search::draft(&noise::doubled(&source, order)?, order)?,
        Work::Repair { .. } | Work::RemoveShimmer => source.clone(),
    };
    let motion = match frames {
        0 => None,
        frames => {
            let searched = match work {
                Work::Repair { .. } => search::without_combs(draft.clone())?,
                Work::Deinterlace(_) | Work::RemoveShimmer => draft.clone(),
            };
            Some(search::motion(searched, settings.range, frames)?)
        }
    };
    let (mut source, mut noise) = (source, None);
    if let Some(settings) = &settings.noise {
        let motion = motion.as_ref();
        let cleaned = noise::cleaned(&draft, motion, settings)?;
        if settings.cleans_source {
            let cleaned = match work {
                Work::Deinterlace(order) => own_rows::interlaced(cleaned.clone(), order)?,
                Work::Repair { .. } | Work::RemoveShimmer => cleaned.clone(),
            };
            // The frames keep what those of the source state, such as their times.
            source = source.calculate([cleaned], &PlaneFormulas::all(Formula::clip(1)))?;
        }
        if settings.is_given_back() {
            let own = noise::difference(draft, cleaned)?;
            let all = match work {
                Work::Deinterlace(order) => noise::in_all_rows(own, order, settings)?,
                Work::Repair { .. } | Work::RemoveShimmer => own,
            };
            noise = Some(noise::steadied(all, motion, settings)?);
        }
    }
    let bobbed = match work {
        Work::Deinterlace(order) => bob(source.clone(), order, settings)?,
        Work::Repair { order, difference } => {
            let frames = source;
            source = own_rows::interlaced(frames.clone(), order)?;
            let bobbed = bob(source.clone(), order, settings)?;
            match &motion {
                Some(motion) if masks => repaired(frames, bobbed, motion, difference)?,
                _ => bobbed,
            }
        }
        Work::RemoveShimmer => source.clone(),
    };
    let deinterlacer = Deinterlacer {
        order: work.order(),
        settings,
        motion,
        noise,
    };
    deinterlacer.run(&source, bobbed)
}

/// Fills in the missing rows of each field. The own rows stay as they are.
fn bob(clip: Clip, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
    clip.nnedi3(FilledRows::of_both_fields(order), &settings.interpolation)
}

/// Takes `bobbed` where `frames` differ from the next one along the motion, or from the one before
/// if the next one is of another scene or not there. The original leaves those as they are.
/// Elsewhere they are good as they are.
fn repaired(frames: Clip, bobbed: Clip, motion: &Motion, difference: f32) -> Result<Clip> {
    let mut mask = MotionMaskSettings::default();
    mask.kind = MotionMaskKind::Difference(difference);
    mask.offset = 1;
    let to_next = frames.clone().motion_mask(motion, &mask)?;
    mask.offset = -1;
    // All of a frame that is a scene of its own is filled in.
    mask.other_scene = 1.0;
    let to_last = frames.clone().motion_mask(motion, &mask)?;
    let mut end = MotionMaskSettings::default();
    end.kind = MotionMaskKind::OtherScene;
    end.offset = 1;
    let end = frames.clone().motion_mask(motion, &end)?;
    let choice = Formula::clip(2)
        .is_above(0.0)
        .choose(Formula::clip(1), Formula::clip(0));
    let mask = to_next.calculate([to_last, end], &PlaneFormulas::all(choice))?;
    frames.merge(bobbed, mask)
}

impl Deinterlacer<'_> {
    fn run(&self, source: &Clip, bobbed: Clip) -> Result<Clip> {
        let settings = self.settings;
        let mut made = self.binomial_mean(bobbed.clone(), settings.smooth_frames)?;
        if settings.source_match != QtgmcSourceMatch::Off {
            made = self.matched(source, made)?;
        }
        if let Some(order) = self.order
            && settings.lossless == QtgmcLossless::BeforeSharpening
            && settings.smooth_frames > 0
        {
            made = lossless(made, &bobbed, order)?;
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
            mean.most_difference = [settings.final_difference; 3];
            made = made.degrain(motion, &mean)?;
        }
        made = shimmer::only_thin(made, &bobbed)?;
        if settings.limits_last {
            made = sharpen::limited(made, &bobbed, self.motion.as_ref(), settings)?;
        }
        // Otherwise the rows of the source are still there.
        let is_changed =
            settings.smooth_frames > 0 || settings.final_frames > 0 || settings.thinning > 0.0;
        let order = self
            .order
            .filter(|_| settings.lossless == QtgmcLossless::AtTheEnd);
        if let Some(order) = order
            && is_changed
        {
            made = lossless(made, &bobbed, order)?;
        }
        let noisy = noise::with_noise(made.clone(), noise, part(|noise| noise.part_at_the_end))?;
        let is_cleaned = settings
            .noise
            .as_ref()
            .is_some_and(|noise| noise.cleans_source);
        match order {
            // These rows still have all their noise.
            Some(order) if !is_cleaned => own_rows::with_own(noisy, &made, order),
            _ => Ok(noisy),
        }
    }

    fn binomial_mean(&self, clip: Clip, frames: usize) -> Result<Clip> {
        let Some(motion) = self.motion.as_ref().filter(|_| frames > 0) else {
            return Ok(clip);
        };
        let mut mean = DegrainSettings::default();
        mean.frames = frames;
        mean.most_difference = [self.settings.smooth_difference; 3];
        mean.shares = shares(frames);
        clip.degrain(motion, &mean)
    }

    /// Frames like those of the source.
    fn as_source(&self, clip: Clip) -> Result<Clip> {
        match self.order {
            Some(order) => own_rows::interlaced(clip, order),
            None => Ok(clip),
        }
    }

    /// Full frames from those like the source's.
    fn bobbed(&self, clip: Clip) -> Result<Clip> {
        match self.order {
            Some(order) => bob(clip, order, self.settings),
            None => Ok(clip),
        }
    }

    /// `made` is the first mean. Changes the source by what that lost, and begins anew.
    fn matched(&self, source: &Clip, made: Clip) -> Result<Clip> {
        let frames = self.settings.smooth_frames;
        let fields = self.as_source(made)?;
        let adjusted = corrected(source.clone(), fields, frames)?;
        let bobbed = self.bobbed(adjusted)?;
        let matched = self.binomial_mean(bobbed, frames)?;
        if self.settings.source_match == QtgmcSourceMatch::Once {
            return Ok(matched);
        }
        let soft =
            SampleRead::clip(0).weighted([[1.0, 2.0, 1.0], [2.0, 4.0, 2.0], [1.0, 2.0, 1.0]]);
        let own = Formula::clip(0);
        let sharp = &own + (&own - soft / 16.0) * ENHANCEMENT;
        let sharp = matched.calculate([], &PlaneFormulas::all(sharp))?;

        let fields = self.as_source(sharp.clone())?;
        let missing = PlaneFormulas::all(Formula::clip(0) - Formula::clip(1) + 128.0);
        let missing = source.clone().calculate([fields], &missing)?;
        let missing = self.bobbed(missing)?;
        let mut found = self.binomial_mean(missing.clone(), REFINED_FRAMES)?;
        if self.settings.source_match == QtgmcSourceMatch::ThreeTimes {
            let adjusted = corrected(missing, found, REFINED_FRAMES)?;
            found = self.binomial_mean(adjusted, REFINED_FRAMES)?;
        }
        let sum = Formula::clip(0) + Formula::clip(1) - 128.0;
        sharp.calculate([found], &PlaneFormulas::all(sum))
    }
}

fn lossless(made: Clip, bobbed: &Clip, order: FieldOrder) -> Result<Clip> {
    let woven = own_rows::with_own(made, bobbed, order)?;
    own_rows::without_combs(woven, order)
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
        let mut search = revontulet_motion::MotionSearchSettings::default();
        search.frames = 2;
        let settings = QtgmcSettings::default();
        let deinterlacer = Deinterlacer {
            order: Some(FieldOrder::TopFirst),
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

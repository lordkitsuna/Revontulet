//! Making frames that a clip has lost, as `replace_dupes` and `decimation_fixer` of soifunc do.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::Pick;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::Read;
use revontulet_motion::InterpolateSettings;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;
use revontulet_motion::RebuildReason;
use revontulet_motion::RebuildSettings;
use revontulet_motion::SearchSettings;

use crate::floats;

/// Motion can be known for frames that are 6 apart, so 5 can be between them.
const MOST_IN_A_ROW: usize = 5;

/// What a frame is like, as numbers in a clip.
const NEW: f32 = 0.0;
const REPEATED: f32 = 1.0;

/// Can be divided by all numbers up to `MOST_IN_A_ROW + 1`.
const PERIOD: f32 = 60.0;

/// How [`replace_repeated`](crate::ScriptsExt::replace_repeated) finds repeated frames.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ReplaceRepeatedSettings {
    /// A frame that differs from the one before by at most this is a repetition. This is a mean
    /// over the brightness of all samples, in steps of 8-bit video, from 0 to 255. 0.13 by
    /// default.
    pub threshold: f32,
    /// How many repetitions in a row to replace at most, from 1 to 5, which is the default. If
    /// there are more, the picture is taken to stand still, and all of them stay.
    pub longest: usize,
}

impl Default for ReplaceRepeatedSettings {
    fn default() -> Self {
        Self {
            threshold: 0.13,
            longest: MOST_IN_A_ROW,
        }
    }
}

pub(crate) fn replace_repeated(clip: Clip, settings: &ReplaceRepeatedSettings) -> Result<Clip> {
    const NAME: &str = "replace_repeated";
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if !(0.0..=255.0).contains(&settings.threshold) {
        let reason = format!("it is {}, but must be from 0 to 255", settings.threshold);
        return invalid("threshold", reason);
    }
    if !(1..=MOST_IN_A_ROW).contains(&settings.longest) {
        let reason = format!(
            "it is {}, but must be from 1 to {MOST_IN_A_ROW}",
            settings.longest
        );
        return invalid("longest", reason);
    }
    refuse_rgb(NAME, &clip)?;
    let count = clip.info().frame_count;
    // One frame has to be there on each side.
    let longest = settings.longest.min(count.saturating_sub(2));
    if longest == 0 {
        return Ok(clip);
    }
    let motion = motion(&clip, longest + 1)?;
    let mut made = Vec::new();
    for length in 1..=longest {
        // The frames that stay are `length + 1` apart, so each of these has its own place for them.
        for kept in 0..=length {
            let mut settings = RebuildSettings::default();
            settings.reason = RebuildReason::Repeated;
            settings.frames = (0..count)
                .filter(|frame| frame % (length + 1) != kept)
                .collect();
            made.push(clip.clone().rebuild_frames(&motion, &settings)?);
        }
    }
    let choice = choice(states(&clip, settings.threshold)?, longest)?;
    clip.pick_by(made, choice)
}

pub(crate) fn refuse_rgb(name: &'static str, clip: &Clip) -> Result<()> {
    if clip.info().layout == PlaneLayout::Rgb {
        return Err(Error::UnsupportedLayout {
            filter: name,
            found: PlaneLayout::Rgb,
        });
    }
    Ok(())
}

/// Frames that are far apart need large blocks.
fn motion(clip: &Clip, frames: usize) -> Result<Motion> {
    let mut search = SearchSettings::default();
    (search.frames, search.block_size, search.overlap) = (frames, 16, 8);
    clip.clone().find_motion(&search)
}

/// One sample for each frame, which says what it is like compared with the one before.
fn states(clip: &Clip, threshold: f32) -> Result<Clip> {
    let brightness = floats::of(clip.clone().plane(0)?)?;
    let change = (Formula::clip(0) - Read::clip(0).later(-1)).abs();
    let change = brightness.calculate([], &PlaneFormulas::all(change))?;
    let change = change.plane_average().crop(0..1, 0..1)?;
    // The first frame reads itself.
    let is_new = Formula::clip(0).is_above(threshold) | Formula::frame().is_below(0.5);
    change.calculate([], &PlaneFormulas::all(is_new.choose(NEW, REPEATED)))
}

/// Which clip to show: 0 is the one that `states` tells about. After it, there are for each length
/// of a run those that keep every frame whose number divided by `length + 1` leaves 0, then 1 and
/// so on.
fn choice(states: Clip, longest: usize) -> Result<Clip> {
    let is_repeated = |later: isize| Formula::from(Read::clip(0).later(later)).is_above(0.5);
    // How many repetitions there are up to this frame, and how many after it. Counts can end one
    // above the limit. Beyond the clip this frame is read again, so a run at its end is too long.
    let mut before = Formula::from(0.0);
    for back in (0..=longest).rev() {
        before = is_repeated(-back.cast_signed()).choose(before + 1.0, 0.0);
    }
    let mut after = Formula::from(0.0);
    for later in (1..=longest).rev() {
        after = is_repeated(later.cast_signed()).choose(after + 1.0, 0.0);
    }
    let length = &before + &after;
    let distance = &length + 1.0;
    // The last good frame, divided by the distance: `remainder` stays exact for large numbers.
    let kept = remainder(Formula::frame(), PERIOD) + PERIOD - &before;
    let kept = remainder(kept, distance);
    let number = (&length - 1.0) * (&length + 2.0) / 2.0 + kept + 1.0;
    let is_replaced = before.is_above(0.5) & length.is_below(longest as f32 + 0.5);
    states.calculate(
        [],
        &PlaneFormulas::all(is_replaced.choose(number.round(), 0.0)),
    )
}

/// What is left after dividing whole numbers. A GPU may round a quotient wrongly, so it can be one
/// off for large numbers.
fn remainder(number: Formula, by: impl Into<Formula>) -> Formula {
    let by = by.into();
    let rest = &number - ((&number + 0.5) / &by).floor() * &by;
    let rest = rest.is_below(-0.5).choose(&rest + &by, &rest);
    rest.is_above(&by - 0.5).choose(&rest - &by, &rest)
}

pub(crate) fn undo_decimation(clip: Clip, cycle: usize, offset: usize) -> Result<Clip> {
    const NAME: &str = "undo_decimation";
    let invalid = |argument, reason| {
        Err(Error::InvalidArgument {
            filter: NAME,
            argument,
            reason,
        })
    };
    if !(2..=1000).contains(&cycle) {
        let reason = format!("it is {cycle}, but must be from 2 to 1000");
        return invalid("cycle", reason);
    }
    if offset >= cycle - 1 {
        let reason = format!(
            "it is {offset}, but of {cycle} frames only {} are left",
            cycle - 1
        );
        return invalid("offset", reason);
    }
    refuse_rgb(NAME, &clip)?;
    let info = clip.info().clone();
    let Some(rate) = info.frame_rate else {
        let reason = "it has no constant frame rate, so the times of its frames show the gaps";
        return invalid("clip", reason.to_owned());
    };
    let Some(rate) = sped_up(rate, cycle) else {
        return invalid("clip", format!("its frame rate {rate:?} is too large"));
    };
    // Nothing can be made before the first frame.
    let first = if offset == 0 { cycle - 1 } else { offset };
    let gaps = info.frame_count.saturating_sub(first);
    let count = info.frame_count.saturating_add(gaps.div_ceil(cycle - 1));
    let motion = motion(&clip, 1)?;
    let doubled = clip.interpolate(&motion, &InterpolateSettings::default())?;
    let made = doubled.rearrange([], count, move |n| Pick::new(0, place(n, first, cycle)))?;
    made.set_frame_rate(rate)
}

/// Where frame `n` is in the clip with twice as many frames. Before frame `first` of the shorter
/// clip, and then before every `cycle - 1`th, one is made.
fn place(n: usize, first: usize, cycle: usize) -> usize {
    let Some(after) = n.checked_sub(first) else {
        return 2 * n;
    };
    let source = first + after / cycle * (cycle - 1);
    match after % cycle {
        0 => 2 * source - 1,
        more => 2 * (source + more - 1),
    }
}

/// The rate with one more frame in each `cycle`.
fn sped_up(rate: Rational, cycle: usize) -> Option<Rational> {
    let cycle = i64::try_from(cycle).ok()?;
    let numerator = rate.numerator.checked_mul(cycle)?;
    let denominator = rate.denominator.checked_mul(cycle - 1)?;
    Rational::new(numerator, denominator).reduced()
}

#[cfg(test)]
mod tests {
    use revontulet_api::ClipInfo;
    use revontulet_api::FrameProperties;
    use revontulet_api::FrameShape;
    use revontulet_api::SampleFormat;

    use super::*;

    /// The choice in words, for frame `n` of a clip with such states.
    fn expected(states: impl Fn(usize) -> f32, count: usize, longest: usize, n: usize) -> usize {
        let is_repeated = |n: usize| states(n) == REPEATED;
        let Some(kept) = (0..=n).rev().find(|&n| !is_repeated(n)) else {
            return 0;
        };
        let Some(next) = (n..count).find(|&n| !is_repeated(n)) else {
            return 0;
        };
        let length = next.saturating_sub(kept + 1);
        if kept == n || length > longest {
            return 0;
        }
        let shorter: usize = (1..length).map(|length| length + 1).sum();
        1 + shorter + kept % (length + 1)
    }

    #[test]
    fn the_choice_stays_exact_in_long_clips() {
        // Runs of all lengths up to 7. The first clips end with one.
        let state = |n: usize| match n % 38 {
            0 | 2 | 5 | 9 | 14 | 20 | 27 | 35 | 37 => NEW,
            _ => REPEATED,
        };
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 1, 1);
        for (count, longest) in [(122, 5), (122, 2), (10_000_019, 5), (16_000_000, 4)] {
            let info = ClipInfo::try_new(shape, count).expect("a valid clip");
            let paint = move |at: revontulet_testkit::Position| state(at.frame) / 255.0;
            let stated = FrameProperties::default();
            let states = revontulet_testkit::painted_clip(info, stated, paint);
            let first = count - 120;
            let made = choice(states, longest).and_then(|choice| choice.trim(first..));
            let made = made.expect("valid");
            let frames = revontulet_testkit::render_all(&made).expect("it renders");
            for (n, frame) in frames.iter().enumerate() {
                let found = frame.rows::<f32>(0).expect("floats").next().expect("a row")[0];
                let expected = expected(state, count, longest, first + n);
                assert!(
                    (found * 255.0 - expected as f32).abs() < 0.1,
                    "{count}, {n}: {found}"
                );
            }
            revontulet_testkit::check_gpu(&made, 1e-4);
        }
    }

    #[test]
    fn a_frame_comes_in_before_every_few() {
        // Uneven ones are made.
        let places =
            |first, cycle| -> Vec<usize> { (0..9).map(|n| place(n, first, cycle)).collect() };
        assert_eq!(places(4, 5), [0, 2, 4, 6, 7, 8, 10, 12, 14]);
        assert_eq!(places(1, 5), [0, 1, 2, 4, 6, 8, 9, 10, 12]);
        assert_eq!(places(1, 2), [0, 1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn rates_grow_by_the_frames_that_were_lost() {
        let film = Rational::new(24_000, 1001);
        assert_eq!(sped_up(film, 5), Some(Rational::new(30_000, 1001)));
        assert_eq!(sped_up(Rational::new(i64::MAX, 1), 5), None);
    }
}

//! Finding the motion.
//!
//! Fields do not show the same rows, so a search among them would find motion where nothing
//! moves. It looks at a soft picture instead, in which the rows make no difference.

use revontulet_api::Clip;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::ResizeKernel;
use revontulet_filters::SampleRead;
use revontulet_motion::Motion;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionRefineSettings;
use revontulet_motion::MotionSearchSettings;

use super::own_rows;
use super::shimmer;

/// Blocks that differ more count as changed. With so many of them, it is another scene. With the
/// original's 180, grain alone can look like that, and then nothing gets smoothed.
const SCENE_DIFFERENCE: u16 = 400;
const SCENE_SHARE: f32 = 0.385;

/// The standard deviation of the blur, in samples, and how much it counts.
const BLUR: f32 = 1.96;
const OPACITY: f32 = 0.9;

/// In steps of 8-bit video: how far the result may be from the smoothed picture, where edges are
/// so strong that they stay, how wide the passage to that is, and how much of them comes back.
const MOST_CHANGE: f32 = 3.0;
const EDGE: f32 = 7.0;
const PASSAGE: f32 = 1.0;
const EDGE_CHANGE: f32 = 2.0;

/// From this mean difference on, in steps of 8-bit video, frames show different scenes.
const CUT: f32 = 25.5;

/// How much brighter differences in dark parts count, and how far those go.
const DARK_SLOPE: f32 = 2.0;
const DARK_PART: f32 = 0.0625;

/// `draft` comes from [`draft`], and whole numbers are in `range`.
pub(super) fn motion(draft: Clip, range: ColourRange, frames: usize) -> Result<Motion> {
    let soft = soft(draft, range)?;
    let mut search = MotionSearchSettings::default();
    search.frames = frames;
    search.block_size = 16;
    search.overlap = 8;
    search.scene_difference = SCENE_DIFFERENCE;
    search.scene_share = SCENE_SHARE;
    let motion = soft.clone().find_motion(&search)?;
    let mut refine = MotionRefineSettings::default();
    refine.block_size = 8;
    refine.overlap = 4;
    refine.scene_difference = SCENE_DIFFERENCE;
    refine.scene_share = SCENE_SHARE;
    soft.refine_motion(&motion, &refine)
}

/// Fills in the missing rows on a cubic curve (Catmull-Rom), which looks alike in both fields.
/// `bobbed` has a frame for each field.
pub(super) fn draft(bobbed: &Clip, order: FieldOrder) -> Result<Clip> {
    let row = |down| Formula::from(SampleRead::clip(0).shifted(0, down));
    let near = (row(-1) + row(1)) * 9.0;
    let made = (near - row(-3) - row(3)) / 16.0;
    let formula = own_rows::is_own(order).choose(Formula::clip(0), made);
    bobbed.clone().calculate([], &PlaneFormulas::all(formula))
}

/// Blurs combs away that a bad deinterlacer has left.
pub(super) fn without_combs(clip: Clip) -> Result<Clip> {
    clip.blur(Blur::None, Blur::Binomial(1))
}

fn soft(draft: Clip, range: ColourRange) -> Result<Clip> {
    let smooth = shimmer::only_thin(mean_over_time(&draft)?, &draft)?;
    let blurred = smooth
        .clone()
        .blur(Blur::Gaussian(BLUR), Blur::Gaussian(BLUR))?;

    let [smooth_sample, blurred_sample, own] = [0, 1, 2].map(Formula::clip);
    let to_own = (own - &smooth_sample).clamp(-MOST_CHANGE, MOST_CHANGE);
    let to_blurred = (blurred_sample - &smooth_sample) * OPACITY;
    // Half of what lies between the two. At edges it is only `EDGE_CHANGE`.
    let half = (&to_own - to_blurred) * 0.5;
    let above = (half.abs() + (PASSAGE - EDGE) / 2.0) / PASSAGE;
    let above = above.clamp(0.0, 1.0);
    let passage = &above * &above * (Formula::from(3.0) - &above * 2.0);
    let sign = half
        .is_above(0.0)
        .choose(1.0, half.is_below(0.0).choose(-1.0, 0.0));
    let kept = &half + (&half - sign * EDGE_CHANGE) * passage;
    let made = smooth_sample + to_own - kept;

    let is_full = range == ColourRange::Full || draft.info().sample.is_float();
    let formulas = brighter_darks(&made, is_full);
    smooth.calculate([blurred, draft], &formulas)
}

/// Uses the full range, with more of it for dark parts, where differences are small.
fn brighter_darks(sample: &Formula, is_full: bool) -> PlaneFormulas {
    let (brightness, colour) = if is_full {
        (sample / 255.0, sample.clone())
    } else {
        (
            (sample - 16.0) / 219.0,
            (sample - 128.0) * (255.0 / 224.0) + 128.0,
        )
    };
    let brightness = brightness.clamp(0.0, 1.0);
    let curve = (DARK_SLOPE - 1.0) * DARK_PART;
    let factor = Formula::from(curve * (1.0 + DARK_PART)) / (&brightness + DARK_PART);
    let brightness = brightness * (factor + 1.0 - curve) * 255.0;
    PlaneFormulas::new([Some(brightness), Some(colour.clone()), Some(colour)])
}

/// A binomial mean over five frames. In place of those of another scene it takes the frame itself,
/// as at the ends of the clip.
fn mean_over_time(clip: &Clip) -> Result<Clip> {
    let info = clip.info();
    // White if the next frame shows another scene. One sample for each frame, and then as many as
    // each plane has.
    let next = Formula::from(SampleRead::clip(0).later(1));
    let difference = PlaneFormulas::all((next - Formula::clip(0)).abs());
    let difference = clip.clone().plane(0)?.calculate([], &difference)?;
    let difference = difference.resize(1, 1, ResizeKernel::Mean)?;
    let is_cut = Formula::clip(0).is_above(CUT);
    let cut = difference.calculate([], &PlaneFormulas::all(is_cut.choose(255.0, 0.0)))?;
    let sizes = (0..info.plane_count()).filter_map(|plane| info.plane_size(plane));
    let cuts = sizes.map(|size| {
        let cut = cut.clone();
        cut.resize(size.width, size.height, ResizeKernel::Point)
    });
    let cuts = cuts.collect::<Result<Vec<_>>>()?;

    let mean = |cuts: usize| {
        let sample = |frames| Formula::from(SampleRead::clip(0).later(frames));
        let cut_after = |frames| {
            let cut = SampleRead::clip(cuts).plane(0).later(frames);
            Formula::from(cut).is_above(0.0)
        };
        let own = || sample(0);
        let one_later = cut_after(0).choose(own(), sample(1));
        let two_later = cut_after(0).choose(own(), cut_after(1).choose(own(), sample(2)));
        let one_before = cut_after(-1).choose(own(), sample(-1));
        let two_before = cut_after(-1).choose(own(), cut_after(-2).choose(own(), sample(-2)));
        (two_before + two_later + (one_before + one_later) * 4.0 + sample(0) * 6.0) / 16.0
    };
    let formulas = [1, 2, 3].map(|number| (number <= cuts.len()).then(|| mean(number)));
    clip.clone().calculate(cuts, &PlaneFormulas::new(formulas))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qtgmc::painted;

    #[test]
    fn missing_rows_are_made_of_the_own_ones() -> Result<()> {
        for (order, first) in [(FieldOrder::TopFirst, 0), (FieldOrder::BottomFirst, 1)] {
            let bobbed = painted::rows(2, move |n, y| {
                let is_own = (y + n + first) % 2 == 0;
                if is_own { 50.0 + 4.0 * y as f32 } else { 0.0 }
            });
            let made = draft(&bobbed, order)?;
            for n in 0..2 {
                for (y, found) in painted::column(&made, n).into_iter().enumerate() {
                    let expected = 50.0 + 4.0 * y as f32;
                    let is_inside = (3..painted::HEIGHT - 3).contains(&y);
                    assert!(
                        !is_inside || (found - expected).abs() < 0.01,
                        "{order:?}, row {y}: {found}, {expected}"
                    );
                }
            }
        }
        Ok(())
    }

    /// The numbers are those of the original's `prefilter_to_full_range`.
    #[test]
    fn dark_parts_get_more_of_the_range() -> Result<()> {
        let samples = [16.0, 20.0, 30.0, 60.0, 126.0, 200.0, 235.0, 250.0];
        // It had 16 bits, where these are 256 times as large. The range ends at 257 times 255.
        let scale = |is_full| if is_full { 256.0 / 257.0 } else { 1.0 };
        let limited = [0.0, 8.195, 23.844, 60.946, 135.136, 216.619, 255.0, 255.0];
        let full = [
            23.409, 28.086, 39.058, 69.401, 132.693, 202.451, 235.311, 249.377,
        ];
        for (is_full, expected) in [(false, limited), (true, full)] {
            let clip = painted::rows(1, move |_, y| samples[y % 8] * scale(is_full));
            let made = clip.calculate([], &brighter_darks(&Formula::clip(0), is_full))?;
            painted::check_column(&made, 0, |y| expected[y % 8]);
        }
        Ok(())
    }

    #[test]
    fn the_mean_stops_at_other_scenes() -> Result<()> {
        let samples = [10.0, 26.0, 58.0, 200.0, 216.0, 184.0, 190.0];
        let mean = |own: f32, near: [f32; 2], far: [f32; 2]| {
            (own * 6.0 + (near[0] + near[1]) * 4.0 + far[0] + far[1]) / 16.0
        };
        // From 26 to 58 is a cut too, as is 184 from 216.
        let expected = [
            mean(10.0, [10.0, 26.0], [10.0, 10.0]),
            mean(26.0, [10.0, 26.0], [26.0, 26.0]),
            mean(58.0, [58.0; 2], [58.0; 2]),
            mean(200.0, [200.0, 216.0], [200.0, 200.0]),
            mean(216.0, [200.0, 216.0], [216.0, 216.0]),
            mean(184.0, [184.0, 190.0], [184.0, 184.0]),
            mean(190.0, [184.0, 190.0], [190.0, 190.0]),
        ];
        let made = mean_over_time(&painted::rows(7, move |n, _| samples[n]))?;
        for (n, expected) in expected.into_iter().enumerate() {
            let found = painted::column(&made, n)[9];
            assert!(
                (found - expected).abs() < 0.02,
                "frame {n}: {found}, {expected}"
            );
        }
        revontulet_testkit::check_gpu(&made, 1e-5);
        Ok(())
    }

    #[test]
    fn black_bars_do_not_hide_a_scene() -> Result<()> {
        let clip = painted::rows(4, |n, y| match (y, n) {
            (0..4 | 28.., _) => 0.0,
            (_, 0..2) => 100.0,
            _ => 138.0,
        });
        let made = mean_over_time(&clip)?;
        for (n, expected) in [(1, 100.0), (2, 138.0)] {
            assert!(
                (painted::column(&made, n)[9] - expected).abs() < 0.02,
                "{n}"
            );
        }
        Ok(())
    }

    #[test]
    fn a_flickering_row_is_no_scene() -> Result<()> {
        let clip = painted::rows(4, |n, y| match (y, n % 2) {
            (0, 0) => 16.0,
            (0, _) => 235.0,
            (_, 0) => 100.0,
            _ => 104.0,
        });
        let found = painted::column(&mean_over_time(&clip)?, 1)[9];
        // The frame two before it does not exist, so it counts itself.
        let expected = (104.0 * 8.0 + 100.0 * 8.0) / 16.0;
        assert!((found - expected).abs() < 0.02, "{found}, {expected}");
        Ok(())
    }

    #[test]
    fn floats_always_use_the_full_range() -> Result<()> {
        let made = soft(painted::rows(1, |_, _| 10.0), ColourRange::Limited)?;
        assert!(
            painted::column(&made, 0)[9] > 10.0,
            "all below 16 became black"
        );
        Ok(())
    }

    #[test]
    fn shimmer_does_not_reach_the_search() -> Result<()> {
        let shimmer = painted::rows(9, |n, y| if (n + y) % 2 == 0 { 105.0 } else { 95.0 });
        let made = soft(shimmer, ColourRange::Full)?;
        let column = painted::column(&made, 4);
        let height = (column[10] - column[11]).abs();
        assert!((2.0..5.0).contains(&height), "{height} is left of 10");
        Ok(())
    }
}

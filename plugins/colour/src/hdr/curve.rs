//! The curve that fits the brightness of a scene into that of ordinary video.
//!
//! This is worked out on the CPU: it is a short table for each frame.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;

use crate::hdr::filter::HdrCurve;
use crate::hdr::filter::NAME;
use crate::hdr::light;
use crate::hdr::tone::Ends;
use crate::hdr::tone::HdrToneCurve;
use crate::hdr::tone::Task;

/// How many entries a curve has, from black to the peak. They are closer near black, where some
/// curves are steep: an entry is for the square of its part of the way in PQ.
const ENTRIES: usize = 512;
/// The numbers after them: black, 1 divided by the range from there to the peak in PQ, and the peak
/// afterwards.
pub(crate) const NUMBERS: usize = ENTRIES + 3;

// The middle of the curve goes with the mean brightness, but keeps so far from both ends.
const LEAST_MIDDLE: f64 = 0.1;
const USUAL_MIDDLE: f64 = 0.4;
const MOST_MIDDLE: f64 = 0.8;
/// How far the middle moves with the range, rather than staying as bright as it is.
const ADAPTATION: f64 = 0.4;

/// A frame counts less the more its mean brightness differs, from the first to nothing at the
/// second. No frame before one that counts nothing does.
const SAME_SCENE: f32 = 0.01;
const OTHER_SCENE: f32 = 0.03;

/// How bright a scene is, in PQ.
#[derive(Clone, Copy, Debug)]
struct Scene {
    peak: f64,
    /// `None` if it is not known.
    mean: Option<f64>,
}

/// A curve as the filter reads it.
pub(crate) struct Curve<'frame>(pub(crate) &'frame [f32]);

fn mix(from: f64, to: f64, part: f64) -> f64 {
    from + (to - from) * part
}

fn smooth_step(from: f64, to: f64, x: f64) -> f64 {
    let part = ((x - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// What a curve has to do for a scene.
fn task(scene: Scene, hdr: HdrCurve) -> Task {
    let black_after = light::to_pq(light::BLACK);
    let black = match hdr {
        HdrCurve::Pq => light::to_pq(0.0),
        // It is as dark as the screen can be.
        HdrCurve::Hlg => black_after,
    };
    let white = light::to_pq(light::WHITE);
    // Even the darkest scene is made for a screen of 100 candela per square metre.
    let peak = scene.peak.clamp(light::to_pq(0.01), 1.0);
    let peak_after = white.min(peak);

    let usual = mix(black, peak, USUAL_MIDDLE);
    let middle = scene.mean.unwrap_or(usual).clamp(
        mix(black, peak, LEAST_MIDDLE),
        mix(black, peak, MOST_MIDDLE),
    );
    let part = (middle - black) / (peak - black);
    let moved = mix(black_after, peak_after, part);
    let near_ends = 1.0
        - smooth_step(MOST_MIDDLE, USUAL_MIDDLE, part)
            * smooth_step(LEAST_MIDDLE, USUAL_MIDDLE, part);
    let middle_after = mix(middle, moved, mix(ADAPTATION, 1.0, near_ends)).clamp(
        mix(black_after, peak_after, LEAST_MIDDLE),
        mix(black_after, peak_after, MOST_MIDDLE),
    );
    Task {
        before: Ends { black, peak },
        after: Ends {
            black: black_after,
            peak: peak_after,
        },
        middle,
        middle_after,
    }
}

impl Curve<'_> {
    /// Where a brightness goes. The shader does the same.
    pub(crate) fn at(&self, brightness: f32) -> f32 {
        let part = ((brightness - self.0[ENTRIES]) * self.0[ENTRIES + 1]).clamp(0.0, 1.0);
        let place = part.sqrt() * (ENTRIES - 1) as f32;
        let low = (place as usize).min(ENTRIES - 2);
        let near = place - low as f32;
        self.0[low] * (1.0 - near) + self.0[low + 1] * near
    }

    /// The same, but for a part of `strength` a sample keeps its distance from `surroundings`. The
    /// shader does the same.
    pub(crate) fn with_detail(&self, brightness: f32, surroundings: f32, strength: f32) -> f32 {
        let (even, kept) = (
            self.at(brightness),
            self.at(surroundings) + brightness - surroundings,
        );
        let black = light::to_pq(light::BLACK) as f32;
        (even * (1.0 - strength) + kept * strength).clamp(black, self.0[ENTRIES + 2])
    }
}

/// The numbers of a curve for a scene in PQ and in HLG, which are the rows of a frame.
fn both(scene: Scene, curve: HdrToneCurve) -> [Vec<f32>; 2] {
    [HdrCurve::Pq, HdrCurve::Hlg].map(|hdr| {
        let task = task(scene, hdr);
        let shape = task.shape(curve);
        let Ends { black, peak } = task.before;
        let (peak, peak_after) = match curve {
            // It needs no peak, and a scene may have brighter places than those before it.
            HdrToneCurve::Clip => (1.0, light::to_pq(light::WHITE)),
            _ => (peak, task.after.peak),
        };
        let steps = (ENTRIES - 1) as f64;
        let mut numbers = Vec::with_capacity(NUMBERS);
        for entry in 0..ENTRIES {
            let part = (entry as f64 / steps).powi(2);
            numbers.push(shape(mix(black, peak, part)) as f32);
        }
        numbers.extend([black, 1.0 / (peak - black), peak_after].map(|number| number as f32));
        numbers
    })
}

/// WGSL with `curved(brightness)` and `with_detail(brightness, surroundings, strength)`, which read
/// the numbers from a source `curve`, in the row `hdr_curve()`.
pub(crate) fn text() -> String {
    format!(
        "
fn number(n: i32) -> f32 {{ return curve(vec2(n, i32(hdr_curve()))); }}
fn curved(brightness: f32) -> f32 {{
    let part = clamp((brightness - number({ENTRIES})) * number({ENTRIES} + 1), 0.0, 1.0);
    let place = sqrt(part) * {:?};
    let low = min(i32(place), {ENTRIES} - 2);
    return mix(number(low), number(low + 1), place - f32(low));
}}
fn with_detail(brightness: f32, surroundings: f32, strength: f32) -> f32 {{
    let kept = curved(surroundings) + brightness - surroundings;
    return clamp(mix(curved(brightness), kept, strength), {:?}, number({ENTRIES} + 2));
}}
",
        (ENTRIES - 1) as f32,
        light::to_pq(light::BLACK) as f32
    )
}

/// The mean of a frame and those before it, which come first and are the nearest first. Each is
/// the peak and the mean brightness. The further away, the less one counts.
fn settled(own: [f32; 2], before: impl Iterator<Item = [f32; 2]>, frames_before: usize) -> Scene {
    let [mut peak, mut mean] = own.map(f64::from);
    let (mut total, mut same) = (1.0, 1.0);
    for (number, other) in before.enumerate() {
        let change = f64::from((other[1] - own[1]).abs());
        same *= 1.0 - smooth_step(f64::from(SAME_SCENE), f64::from(OTHER_SCENE), change);
        if same <= 0.0 {
            break;
        }
        let near = 1.0 - (number + 1) as f64 / (frames_before + 1) as f64;
        let weight = same * near;
        peak += weight * f64::from(other[0]);
        mean += weight * f64::from(other[1]);
        total += weight;
    }
    Scene {
        peak: peak / total,
        mean: Some(mean / total),
    }
}

enum Known {
    /// From the clip of measured frames.
    Before(usize),
    Always([Vec<f32>; 2]),
}

struct Curves {
    output: ClipInfo,
    known: Known,
    curve: HdrToneCurve,
}

fn output(frame_count: usize) -> Result<ClipInfo> {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, NUMBERS, 2);
    ClipInfo::try_new(shape, frame_count)
}

/// The curves for measured frames.
pub(crate) fn measured(
    brightness: Clip,
    frames_before: usize,
    curve: HdrToneCurve,
) -> Result<Clip> {
    let filter = Curves {
        output: output(brightness.info().frame_count)?,
        known: Known::Before(frames_before),
        curve,
    };
    Ok(Clip::from_filter(vec![brightness], filter))
}

/// One frame with the curves for a peak in candela per square metre.
pub(crate) fn fixed(peak: f32, curve: HdrToneCurve) -> Result<Clip> {
    let scene = Scene {
        peak: light::to_pq(f64::from(peak) / 10_000.0),
        mean: None,
    };
    let filter = Curves {
        output: output(1)?,
        known: Known::Always(both(scene, curve)),
        curve,
    };
    Ok(Clip::from_filter(Vec::new(), filter))
}

fn read(frame: &Frame) -> Result<[f32; 2]> {
    let mut found = [0.0; 2];
    for row in frame.rows::<f32>(0)? {
        found.copy_from_slice(row);
    }
    Ok(found)
}

impl Filter for Curves {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        if let Known::Before(frames) = self.known {
            for frame in n.saturating_sub(frames)..=n {
                requests.frame(0, frame);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let made;
        let numbers = match &self.known {
            Known::Always(numbers) => numbers,
            &Known::Before(frames) => {
                let own = read(inputs.get(0, n)?)?;
                let mut before = Vec::with_capacity(frames);
                for frame in (n.saturating_sub(frames)..n).rev() {
                    before.push(read(inputs.get(0, frame)?)?);
                }
                let scene = settled(own, before.into_iter(), frames);
                made = both(scene, self.curve);
                &made
            }
        };
        let mut output = context.new_frame();
        for (row, numbers) in output.rows_mut::<f32>(0)?.zip(numbers) {
            row.copy_from_slice(numbers);
        }
        Ok(output.finish())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_scenes_are_not_made_brighter() {
        // A peak of 60 candela per square metre counts as 100, which is 0.508 in PQ. That is less
        // than white, so nothing is squeezed.
        let scene = Scene {
            peak: light::to_pq(0.006),
            mean: Some(0.2),
        };
        let task = task(scene, HdrCurve::Pq);
        assert!((task.before.peak - 0.508_078).abs() < 1e-5, "{task:?}");
        assert!((task.after.peak - 0.508_078).abs() < 1e-5, "{task:?}");
    }

    #[test]
    fn frames_behind_a_change_count_less() {
        // The mean of the frame before is 0.02 off, so that it and all before it count half.
        let before = [[0.8, 0.42], [0.8, 0.4]];
        let Scene { peak, mean } = settled([0.7, 0.4], before.into_iter(), 2);
        let (first, second) = (0.5 * 2.0 / 3.0, 0.5 / 3.0);
        let expected = (0.7 + 0.8 * (first + second)) / (1.0 + first + second);
        assert!((peak - expected).abs() < 1e-5, "{peak}, {expected}");
        let expected = (0.4 + 0.42 * first + 0.4 * second) / (1.0 + first + second);
        let mean = mean.expect("it was measured");
        assert!((mean - expected).abs() < 1e-5, "{mean}, {expected}");
    }

    const CURVES: [HdrToneCurve; 18] = [
        HdrToneCurve::spline(0.0),
        HdrToneCurve::spline(0.5),
        HdrToneCurve::spline(1.5),
        HdrToneCurve::bt2390(0.5),
        HdrToneCurve::bt2390(1.0),
        HdrToneCurve::bt2390(2.0),
        HdrToneCurve::Bt2446a,
        HdrToneCurve::St2094_10,
        HdrToneCurve::reinhard(0.01),
        HdrToneCurve::reinhard(0.5),
        HdrToneCurve::mobius(0.01),
        HdrToneCurve::mobius(0.3),
        HdrToneCurve::Hable,
        HdrToneCurve::gamma(0.01),
        HdrToneCurve::gamma(0.3),
        HdrToneCurve::linear(0.5),
        HdrToneCurve::linear(1.0),
        HdrToneCurve::Clip,
    ];

    /// Scenes of 100, 203, 204, 1000 and 10000 candela per square metre, as dark and as bright as
    /// they can be.
    fn tasks() -> Vec<(Scene, HdrCurve, Task)> {
        let mut tasks = Vec::new();
        for peak in [0.01, light::WHITE, 0.0204, 0.1, 1.0] {
            for mean in [None, Some(0.0), Some(0.3), Some(1.0)] {
                for hdr in [HdrCurve::Pq, HdrCurve::Hlg] {
                    let peak = light::to_pq(peak);
                    let scene = Scene { peak, mean };
                    tasks.push((scene, hdr, task(scene, hdr)));
                }
            }
        }
        tasks
    }

    #[test]
    fn curves_go_from_black_to_white_and_never_fall() {
        for (scene, _, task) in tasks() {
            for curve in CURVES {
                let shape = task.shape(curve);
                let Ends { black, peak } = task.before;
                let first = shape(black);
                let mut last = first;
                for step in 1..=200 {
                    let next = shape(mix(black, peak, f64::from(step) / 200.0));
                    // False for what is not a number, too.
                    let is_rising = next >= last - 1e-9;
                    assert!(is_rising, "{curve:?}, {scene:?}, {step}: {last}, {next}");
                    last = next;
                }
                // These two do not fit everything in.
                let is_cut = matches!(curve, HdrToneCurve::Clip);
                let is_dark = curve == HdrToneCurve::linear(0.5);
                let (black, peak) = (task.after.black, task.after.peak);
                let is_black = is_cut || (first - black).abs() < 1e-3;
                assert!(is_black, "{curve:?}, {scene:?}: {first}");
                let is_white = is_cut || is_dark || (last - peak).abs() < 1e-3;
                assert!(is_white, "{curve:?}, {scene:?}: {last}");
            }
        }
    }

    #[test]
    fn tables_are_close_to_their_curves() {
        for (scene, hdr, task) in tasks() {
            for curve in CURVES {
                let numbers = &both(scene, curve)[hdr.row()];
                assert_eq!(numbers.len(), NUMBERS, "{curve:?}");
                let (table, shape) = (Curve(numbers), task.shape(curve));
                let Ends { black, peak } = task.before;
                for step in 0..=1000 {
                    // From below black to above the peak, where the ends repeat.
                    let x = f64::from(step) / 800.0 - 0.1;
                    let end = if curve == HdrToneCurve::Clip {
                        1.0
                    } else {
                        peak
                    };
                    let expected = shape(x.clamp(black, end));
                    let found = f64::from(table.at(x as f32));
                    let message = format!("{curve:?}, {scene:?}, {hdr:?} at {x}");
                    assert!(
                        (found - expected).abs() < 0.001,
                        "{message}: {found}, {expected}"
                    );
                }
            }
        }
    }

    /// The numbers come from the original's formulas, worked out with another program.
    #[test]
    fn curves_have_the_numbers_of_the_original() {
        let spline = HdrToneCurve::spline(0.5);
        let bt2390 = HdrToneCurve::bt2390(1.0);
        for (peak, curve, expected) in [
            (0.03, spline, [0.140_353, 0.263_369, 0.441_675, 0.523_278]),
            (0.03, bt2390, [0.141_327, 0.260_654, 0.450_485, 0.549_347]),
            (0.1, spline, [0.138_122, 0.248_415, 0.412_328, 0.475_271]),
            (0.1, bt2390, [0.147_056, 0.266_469, 0.449_703, 0.521_753]),
        ] {
            let peak = light::to_pq(peak);
            let shape = task(Scene { peak, mean: None }, HdrCurve::Pq).shape(curve);
            for (x, expected) in [0.1, 0.25, 0.45, 0.55].into_iter().zip(expected) {
                let found = shape(x);
                let message = format!("{curve:?}, {peak} at {x}");
                assert!(
                    (found - expected).abs() < 2e-6,
                    "{message}: {found}, {expected}"
                );
            }
        }
    }
}

//! The curve that fits the brightness of a scene into that of ordinary video.
//!
//! This is worked out on the CPU: it is a few numbers for each frame.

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

/// How many numbers a curve has.
pub(crate) const NUMBERS: usize = 8;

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

/// Two curves that meet with the same slope at `middle`. All numbers are in PQ.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Curve {
    pub middle: f32,
    pub middle_after: f32,
    pub slope: f32,
    /// How much the part below bends.
    pub below: f32,
    /// The same for the part above, for its cube and its square.
    pub above: [f32; 2],
    pub peak: f32,
    pub peak_after: f32,
}

fn mix(from: f64, to: f64, part: f64) -> f64 {
    from + (to - from) * part
}

fn smooth_step(from: f64, to: f64, x: f64) -> f64 {
    let part = ((x - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

impl Curve {
    fn new(scene: Scene, hdr: HdrCurve, contrast: f64) -> Self {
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

        // Closer to 1 the less there is to squeeze.
        let squeezed = (1.5 * (peak / peak_after - 1.0)).clamp(0.2, 1.2);
        let slope = (middle_after - black_after) / (middle - black);
        let slope = slope.powf((1.0 - contrast) * squeezed);

        // Below, a parabola through black. Above, a cubic curve that is straight at the peak.
        let (from, to) = (black - middle, black_after - middle_after);
        let below = (to - slope * from) / (from * from);
        let (from, to) = (peak - middle, peak_after - middle_after);
        let over = (slope * from - to) / (2.0 * from * from);
        Self {
            middle: middle as f32,
            middle_after: middle_after as f32,
            slope: slope as f32,
            below: below as f32,
            above: [(over / from) as f32, (-3.0 * over) as f32],
            peak: peak as f32,
            peak_after: peak_after as f32,
        }
    }

    fn numbers(&self) -> [f32; NUMBERS] {
        [
            self.middle,
            self.middle_after,
            self.slope,
            self.below,
            self.above[0],
            self.above[1],
            self.peak,
            self.peak_after,
        ]
    }

    pub(crate) fn from_numbers(numbers: [f32; NUMBERS]) -> Self {
        let [
            middle,
            middle_after,
            slope,
            below,
            cube,
            square,
            peak,
            peak_after,
        ] = numbers;
        Self {
            middle,
            middle_after,
            slope,
            below,
            above: [cube, square],
            peak,
            peak_after,
        }
    }

    /// Where a brightness goes. The shader does the same.
    pub(crate) fn at(&self, brightness: f32) -> f32 {
        let x = brightness.min(self.peak) - self.middle;
        let y = if x > 0.0 {
            ((self.above[0] * x + self.above[1]) * x + self.slope) * x
        } else {
            (self.below * x + self.slope) * x
        };
        let black_after = light::to_pq(light::BLACK) as f32;
        (y + self.middle_after)
            .max(black_after)
            .min(self.peak_after)
    }
}

/// The curves for a scene in PQ and in HLG, which are the rows of a frame.
fn both(scene: Scene, contrast: f64) -> [[f32; NUMBERS]; 2] {
    [HdrCurve::Pq, HdrCurve::Hlg].map(|hdr| Curve::new(scene, hdr, contrast).numbers())
}

/// WGSL with `curved(brightness)`, which reads the numbers from a source `curve`, in the row
/// `hdr_curve()`.
pub(crate) fn text() -> String {
    format!(
        "
fn number(n: i32) -> f32 {{ return curve(vec2(n, i32(hdr_curve()))); }}
fn curved(brightness: f32) -> f32 {{
    let x = min(brightness, number(6)) - number(0);
    var y = (number(3) * x + number(2)) * x;
    if x > 0.0 {{ y = ((number(4) * x + number(5)) * x + number(2)) * x; }}
    return min(max(y + number(1), {:?}), number(7));
}}
",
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
    Always([[f32; NUMBERS]; 2]),
}

struct Curves {
    output: ClipInfo,
    known: Known,
    contrast: f64,
}

fn output(frame_count: usize) -> Result<ClipInfo> {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, NUMBERS, 2);
    ClipInfo::try_new(shape, frame_count)
}

/// The curves for measured frames.
pub(crate) fn measured(brightness: Clip, frames_before: usize, contrast: f32) -> Result<Clip> {
    let filter = Curves {
        output: output(brightness.info().frame_count)?,
        known: Known::Before(frames_before),
        contrast: f64::from(contrast),
    };
    Ok(Clip::from_filter(vec![brightness], filter))
}

/// One frame with the curves for a peak in candela per square metre.
pub(crate) fn fixed(peak: f32, contrast: f32) -> Result<Clip> {
    let scene = Scene {
        peak: light::to_pq(f64::from(peak) / 10_000.0),
        mean: None,
    };
    let contrast = f64::from(contrast);
    let filter = Curves {
        output: output(1)?,
        known: Known::Always(both(scene, contrast)),
        contrast,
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
        let numbers = match self.known {
            Known::Always(numbers) => numbers,
            Known::Before(frames) => {
                let own = read(inputs.get(0, n)?)?;
                let mut before = Vec::with_capacity(frames);
                for frame in (n.saturating_sub(frames)..n).rev() {
                    before.push(read(inputs.get(0, frame)?)?);
                }
                let scene = settled(own, before.into_iter(), frames);
                both(scene, self.contrast)
            }
        };
        let mut output = context.new_frame();
        for (row, numbers) in output.rows_mut::<f32>(0)?.zip(&numbers) {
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
        let curve = Curve::new(scene, HdrCurve::Pq, 0.5);
        assert!((curve.peak - 0.508_078).abs() < 1e-5, "{curve:?}");
        assert!((curve.peak_after - 0.508_078).abs() < 1e-5, "{curve:?}");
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
}

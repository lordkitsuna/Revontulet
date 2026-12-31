//! Moving an enlarged picture back to where it was.
//!
//! Sample `i` of a row is sample `times * i + times / 2 - 1` once the row is enlarged. The
//! samples in between are where they should be, but the picture as a whole is not: its samples
//! should start as far from the edge, in new samples, as they did before in old ones.

use std::sync::Arc;

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

const NAME: &str = "enlarge";

/// How many samples count for a new one.
const TAPS: usize = 6;

struct Centred {
    info: ClipInfo,
    times_across: usize,
    times_down: usize,
    across: GpuShader,
    down: GpuShader,
}

/// The picture is so many times as wide and as high as it was.
pub(crate) fn centred(clip: Clip, times_across: usize, times_down: usize) -> Clip {
    let shader = |way: &str| {
        let text = format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var i = 0; i < {TAPS}; i++) {{
        sum += weights(i) * plane(at + (i32(first()) + i) * {way});
    }}
    return sum;
}}
"
        );
        GpuShader::new(text)
            .source("plane")
            .number("first")
            .table("weights")
    };
    let filter = Centred {
        info: clip.info().clone(),
        times_across,
        times_down,
        across: shader("vec2(1, 0)"),
        down: shader("vec2(0, 1)"),
    };
    Clip::from_filter(vec![clip], filter)
}

/// The samples that make a new one.
struct Taps {
    /// The first one, counted from the place of the new one.
    first: isize,
    weights: [f32; TAPS],
}

impl Taps {
    /// The first sample was `start` steps from the edge of the picture, where one step leads to
    /// the next sample.
    fn new(start: f64, times: usize) -> Self {
        let shift = if times == 1 {
            0.0
        } else {
            let times = times as f64;
            start * (1.0 - times) + times / 2.0 - 1.0
        };
        let whole = shift.floor();
        let weights: [f64; TAPS] =
            std::array::from_fn(|at| spline36((at as f64 - 2.0 - (shift - whole)).abs()));
        let sum: f64 = weights.iter().sum();
        Self {
            first: whole as isize - 2,
            weights: weights.map(|weight| (weight / sum) as f32),
        }
    }
}

/// Cubic splines over six samples, as in `resize`.
fn spline36(x: f64) -> f64 {
    if x < 1.0 {
        ((13.0 / 11.0 * x - 453.0 / 209.0) * x - 3.0 / 209.0) * x + 1.0
    } else if x < 2.0 {
        let x = x - 1.0;
        ((-6.0 / 11.0 * x + 270.0 / 209.0) * x - 156.0 / 209.0) * x
    } else if x < 3.0 {
        let x = x - 2.0;
        ((1.0 / 11.0 * x - 45.0 / 209.0) * x + 26.0 / 209.0) * x
    } else {
        0.0
    }
}

/// For one plane.
struct Shift {
    across: Taps,
    down: Taps,
}

/// A sample to calculate with.
trait Number: Sample {
    fn to_float(self) -> f32;
    /// Rounds, and stays from 0 to `most`.
    fn from_float(number: f32, most: f32) -> Self;
}

impl Number for u8 {
    fn to_float(self) -> f32 {
        self.into()
    }

    fn from_float(number: f32, most: f32) -> Self {
        (number.clamp(0.0, most) + 0.5) as Self
    }
}

impl Number for u16 {
    fn to_float(self) -> f32 {
        self.into()
    }

    fn from_float(number: f32, most: f32) -> Self {
        (number.clamp(0.0, most) + 0.5) as Self
    }
}

impl Number for f32 {
    fn to_float(self) -> f32 {
        self
    }

    fn from_float(number: f32, _most: f32) -> Self {
        number
    }
}

impl Centred {
    fn shift(&self, plane: usize, properties: &FrameProperties) -> Result<Shift> {
        // In steps from the edge, as `resize` has it: luma samples are in the middle of theirs.
        // Chroma samples cover two of those, and are on the first, between both, or on the
        // second.
        const FIRST: f64 = 0.25;
        const MIDDLE: f64 = 0.5;
        const SECOND: f64 = 0.75;
        let layout = self.info.layout;
        let location = match properties.colour.chroma_location {
            ChromaLocation::Unspecified if layout == PlaneLayout::Yuv422 => ChromaLocation::Left,
            stated => stated,
        };
        let is_narrow = plane > 0 && matches!(layout, PlaneLayout::Yuv420 | PlaneLayout::Yuv422);
        let (across, down) = match location {
            _ if !is_narrow => (MIDDLE, MIDDLE),
            ChromaLocation::Left => (FIRST, MIDDLE),
            ChromaLocation::Center => (MIDDLE, MIDDLE),
            ChromaLocation::TopLeft => (FIRST, FIRST),
            ChromaLocation::Top => (MIDDLE, FIRST),
            ChromaLocation::BottomLeft => (FIRST, SECOND),
            ChromaLocation::Bottom => (MIDDLE, SECOND),
            _ => {
                return Err(Error::InvalidArgument {
                    filter: NAME,
                    argument: "clip",
                    reason: "its chroma location is not known: state it with set_colour".to_owned(),
                });
            }
        };
        let down = if layout == PlaneLayout::Yuv420 {
            down
        } else {
            MIDDLE
        };
        Ok(Shift {
            across: Taps::new(across, self.times_across),
            down: Taps::new(down, self.times_down),
        })
    }

    fn move_plane<T: Number>(
        &self,
        input: &Frame,
        plane: usize,
        shift: &Shift,
        output: &mut FrameMut,
    ) -> Result<()> {
        let most = self.info.sample.max_value().map_or(1.0, f32::from);
        let mut moved: Vec<Vec<f32>> = Vec::new();
        for row in input.rows::<T>(plane)? {
            let last = row.len() as isize - 1;
            let sample = |x: usize| {
                let from = x as isize + shift.across.first;
                let taps = (from..).zip(shift.across.weights);
                taps.map(|(x, weight)| row[x.clamp(0, last) as usize].to_float() * weight)
                    .sum()
            };
            moved.push((0..row.len()).map(sample).collect());
        }
        let last = moved.len() as isize - 1;
        let mut sums = vec![0.0; moved[0].len()];
        for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
            sums.fill(0.0);
            let from = y as isize + shift.down.first;
            for (y, weight) in (from..).zip(shift.down.weights) {
                let row = &moved[y.clamp(0, last) as usize];
                for (sum, sample) in sums.iter_mut().zip(row) {
                    *sum += sample * weight;
                }
            }
            for (to, &sum) in to.iter_mut().zip(&sums) {
                *to = T::from_float(sum, most);
            }
        }
        Ok(())
    }
}

impl Filter for Centred {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.info
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, n)?;
        let mut output = context.new_frame_like(input);
        for plane in 0..self.info.plane_count() {
            let shift = self.shift(plane, input.properties())?;
            match self.info.sample {
                SampleFormat::U8 => self.move_plane::<u8>(input, plane, &shift, &mut output)?,
                SampleFormat::F32 => self.move_plane::<f32>(input, plane, &shift, &mut output)?,
                _ => self.move_plane::<u16>(input, plane, &shift, &mut output)?,
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Centred {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        let mut work = GpuWork::new(frame.properties().clone());
        for plane in 0..self.info.plane_count() {
            let shift = self.shift(plane, frame.properties())?;
            let size = self.info.plane_size(plane).expect("the plane exists");
            let moved = work.scratch(size.width, size.height);
            for (shader, taps, from, to) in [
                (&self.across, &shift.across, &frame.plane(plane), &moved),
                (&self.down, &shift.down, &moved, &GpuWork::output(plane)),
            ] {
                let pass = GpuPass::new(shader, to).read(from);
                work.run(
                    pass.number(taps.first as f32)
                        .table(&Arc::from(taps.weights)),
                );
            }
        }
        Ok(work)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Halfway between two samples, by hand from the curve's three pieces.
    #[test]
    fn luma_moves_by_half_a_sample() {
        for times in [2, 4, 8] {
            let taps = Taps::new(0.5, times);
            assert_eq!(taps.first, -3);
            let expected = [
                0.019_737, -0.118_421, 0.598_684, 0.598_684, -0.118_421, 0.019_737,
            ];
            for (found, expected) in taps.weights.into_iter().zip(expected) {
                assert!((found - expected).abs() < 1e-6, "{found}, not {expected}");
            }
        }
    }

    #[test]
    fn numbers_are_rounded_and_held_to_the_range() {
        assert_eq!(u8::from_float(7.6, 255.0), 8);
        assert_eq!(u8::from_float(300.0, 255.0), 255);
        assert_eq!(u16::from_float(7.6, 1023.0), 8);
        assert_eq!(u16::from_float(-3.0, 1023.0), 0);
        assert_eq!(u16::from_float(2000.0, 1023.0), 1023);
    }
}

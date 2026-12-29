//! Following edges from their strong parts to their weak ones.
//!
//! An edge can wind through the whole picture, and each sample depends on the
//! one before it. So this runs on the CPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Inputs;
use revontulet_api::PlaneSize;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use crate::near::Samples;

struct Connect {
    name: &'static str,
    output: ClipInfo,
    /// Edges start at slopes of at least this.
    high: f32,
    /// They go on through slopes of at least this.
    low: f32,
}

/// Turns a clip of slopes into one of `sample` that is white on edges and 0
/// elsewhere.
pub(crate) fn connect(
    name: &'static str,
    slopes: Clip,
    sample: SampleFormat,
    high: f32,
    low: f32,
) -> Clip {
    let mut output = slopes.info().clone();
    output.sample = sample;
    let filter = Connect {
        name,
        output,
        high,
        low,
    };
    Clip::from_filter(vec![slopes], filter)
}

/// Which samples belong to an edge.
fn edges(slopes: &[f32], size: PlaneSize, high: f32, low: f32) -> Vec<bool> {
    let mut is_edge = vec![false; slopes.len()];
    // Holds each sample once at most.
    let mut open = Vec::new();
    for start in 0..slopes.len() {
        if is_edge[start] || slopes[start] < high {
            continue;
        }
        is_edge[start] = true;
        open.push(start);
        while let Some(place) = open.pop() {
            let (x, y) = (place % size.width, place / size.width);
            for y in y.saturating_sub(1)..size.height.min(y + 2) {
                for x in x.saturating_sub(1)..size.width.min(x + 2) {
                    let near = y * size.width + x;
                    if !is_edge[near] && slopes[near] >= low {
                        is_edge[near] = true;
                        open.push(near);
                    }
                }
            }
        }
    }
    is_edge
}

impl Connect {
    fn make<T: Sample>(&self, input: &Frame, output: &mut FrameMut, white: T) -> Result<()> {
        for plane in 0..self.output.plane_count() {
            let slopes = Samples::read(input, plane)?;
            let is_edge = edges(&slopes.samples, slopes.size, self.high, self.low);
            let made = is_edge.chunks_exact(slopes.size.width);
            for (row, is_edge) in output.rows_mut::<T>(plane)?.zip(made) {
                for (sample, is_edge) in row.iter_mut().zip(is_edge) {
                    // New frames are black.
                    if *is_edge {
                        *sample = white;
                    }
                }
            }
        }
        Ok(())
    }
}

impl Filter for Connect {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, n)?;
        let mut output = context.new_frame_like(input);
        match self.output.sample {
            SampleFormat::U8 => self.make(input, &mut output, u8::MAX)?,
            SampleFormat::F32 => self.make(input, &mut output, 1.0_f32)?,
            sample => {
                let white = sample.max_value().unwrap_or(u16::MAX);
                self.make(input, &mut output, white)?;
            }
        }
        Ok(output.finish())
    }
}

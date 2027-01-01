//! A small filter to test the engine with, for tests and the main benchmark.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// Averages each frame with the one before it.
#[must_use]
pub fn blend_previous(clip: Clip) -> Clip {
    let output = clip.info().clone();
    Clip::from_filter(vec![clip], BlendPrevious { output })
}

/// The filter itself, for tests that give it another output than its input's.
pub struct BlendPrevious {
    /// What it says it makes.
    pub output: ClipInfo,
}

impl Filter for BlendPrevious {
    fn name(&self) -> &'static str {
        "blend.previous"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame_clamped(0, n, -1);
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let previous = inputs.get_clamped(0, n, -1)?;
        let current = inputs.get(0, n)?;
        let mut output = context.new_frame_like(current);
        match self.output.sample {
            SampleFormat::U8 => blend(&mut output, previous, current, u8::midpoint)?,
            SampleFormat::F32 => blend(&mut output, previous, current, f32::midpoint)?,
            _ => blend(&mut output, previous, current, u16::midpoint)?,
        }
        Ok(output.finish())
    }
}

fn blend<T: Sample>(
    output: &mut FrameMut,
    previous: &Frame,
    current: &Frame,
    midpoint: fn(T, T) -> T,
) -> Result<()> {
    for plane in 0..output.shape().layout.plane_count() {
        let sources = previous.rows::<T>(plane)?.zip(current.rows::<T>(plane)?);
        for (row, (a, b)) in output.rows_mut::<T>(plane)?.zip(sources) {
            for ((out, a), b) in row.iter_mut().zip(a).zip(b) {
                *out = midpoint(*a, *b);
            }
        }
    }
    Ok(())
}

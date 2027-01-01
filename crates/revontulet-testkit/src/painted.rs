//! Clips whose samples a test chooses.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// Where a sample is.
#[derive(Clone, Copy, Debug)]
pub struct Position {
    /// The number of the frame.
    pub frame: usize,
    /// The number of the plane.
    pub plane: usize,
    /// The column in this plane, from the left.
    pub x: usize,
    /// The row in this plane, from the top.
    pub y: usize,
}

/// A clip in which every frame has `properties`, and `paint` gives the number
/// stored at each position. Integers lose their fraction.
#[must_use]
pub fn painted_clip(
    info: ClipInfo,
    properties: FrameProperties,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let painted = Painted {
        output: info,
        properties,
        paint,
    };
    Clip::from_filter(Vec::new(), painted)
}

struct Painted<P> {
    output: ClipInfo,
    properties: FrameProperties,
    paint: P,
}

impl<P: Fn(Position) -> f32> Painted<P> {
    fn fill<T: Sample>(
        &self,
        output: &mut FrameMut,
        frame: usize,
        convert: fn(f32) -> T,
    ) -> Result<()> {
        for plane in 0..self.output.plane_count() {
            for (y, row) in output.rows_mut::<T>(plane)?.enumerate() {
                for (x, sample) in row.iter_mut().enumerate() {
                    *sample = convert((self.paint)(Position { frame, plane, x, y }));
                }
            }
        }
        Ok(())
    }
}

impl<P: Fn(Position) -> f32 + Send + Sync + 'static> Filter for Painted<P> {
    fn name(&self) -> &'static str {
        "testkit.painted"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut output = context.new_frame();
        *output.properties_mut() = self.properties.clone();
        match self.output.sample {
            SampleFormat::U8 => self.fill(&mut output, n, |value| value as u8)?,
            SampleFormat::F32 => self.fill(&mut output, n, |value| value)?,
            _ => self.fill(&mut output, n, |value| value as u16)?,
        }
        Ok(output.finish())
    }
}

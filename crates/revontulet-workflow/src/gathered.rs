//! Puts the numbers of several measures into one frame.

use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::Filter;
use revontulet::Frame;
use revontulet::FrameShape;
use revontulet::Inputs;
use revontulet::PlaneLayout;
use revontulet::RenderContext;
use revontulet::Requests;
use revontulet::Result;
use revontulet::SampleFormat;

struct Gathered {
    output: ClipInfo,
    /// The plane of each clip that has its number.
    planes: Vec<usize>,
}

/// A clip with a row of numbers in each frame: the first sample of each of these clips in the
/// plane next to it. They have floats and the same length.
///
/// The filter `plane` would not do, as it moves U and V up so that no colour is grey.
pub(crate) fn gathered(numbers: Vec<(Clip, usize)>, frame_count: usize) -> Result<Clip> {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, numbers.len(), 1);
    let output = ClipInfo::try_new(shape, frame_count)?;
    let (clips, planes) = numbers.into_iter().unzip();
    Ok(Clip::from_filter(clips, Gathered { output, planes }))
}

impl Filter for Gathered {
    fn name(&self) -> &'static str {
        "gathered"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for clip in 0..self.planes.len() {
            requests.frame(clip, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut numbers = Vec::with_capacity(self.planes.len());
        for (clip, &plane) in self.planes.iter().enumerate() {
            let frame = inputs.get(clip, n)?;
            let first = frame.rows::<f32>(plane)?.next();
            numbers.extend(first.and_then(|row| row.first()));
        }
        let mut output = context.new_frame();
        for row in output.rows_mut::<f32>(0)? {
            row.copy_from_slice(&numbers);
        }
        Ok(output.finish())
    }
}

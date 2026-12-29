//! Clips made from arithmetic, so tests need no media files.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Inputs;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

/// A clip in which every frame, plane, row and column differs from its
/// neighbours. It plays at 25 frames per second and has some colour properties
/// set. Integer samples stay within their format's range, floats within 0 to 1.
#[must_use]
pub fn generated_clip(info: ClipInfo) -> Clip {
    Clip::from_filter(Vec::new(), Generated { output: info })
}

struct Generated {
    output: ClipInfo,
}

impl Filter for Generated {
    fn name(&self) -> &'static str {
        "testkit.generated"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut frame = context.new_frame();
        let sample = self.output.sample;
        match sample.max_value() {
            None => fill(&mut frame, n, |value| {
                f32::from(value) / f32::from(u16::MAX)
            })?,
            Some(max) if sample == SampleFormat::U8 => fill(&mut frame, n, |value| {
                u8::try_from(value % (max + 1)).expect("the remainder is at most 255")
            })?,
            Some(u16::MAX) => fill(&mut frame, n, |value| value)?,
            Some(max) => fill(&mut frame, n, |value| value % (max + 1))?,
        }
        let properties = frame.properties_mut();
        properties.timestamp = i64::try_from(n).ok().map(|n| Rational::new(n, 25));
        properties.duration = Some(Rational::new(1, 25));
        properties.colour.primaries = ColourPrimaries::Bt709;
        properties.colour.range = ColourRange::Limited;
        properties.field_order = FieldOrder::Progressive;
        Ok(frame.finish())
    }
}

fn fill<T: Sample>(frame: &mut FrameMut, n: usize, convert: impl Fn(u16) -> T) -> Result<()> {
    for plane in 0..frame.shape().layout.plane_count() {
        for (y, row) in frame.rows_mut::<T>(plane)?.enumerate() {
            for (x, sample) in row.iter_mut().enumerate() {
                let value = (x * 7 + y * 31 + plane * 101 + n * 13) % 65_536;
                *sample = convert(u16::try_from(value).expect("the remainder fits in 16 bits"));
            }
        }
    }
    Ok(())
}

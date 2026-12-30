//! Playing clips one after another.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;

const NAME: &str = "splice";

/// `clips` has at least one entry.
pub(crate) fn splice(clips: Vec<Clip>) -> Result<Clip> {
    let mut output = clips[0].info().clone();
    let mut starts = Vec::with_capacity(clips.len());
    let mut frame_count: usize = 0;
    for (number, clip) in clips.iter().enumerate() {
        let info = clip.info();
        if info.shape() != output.shape() {
            return Err(invalid(format!(
                "clip {number}, counted from 0, has the format {:?}, but the first has {:?}",
                info.shape(),
                output.shape()
            )));
        }
        if info.frame_rate.map(Rational::reduced) != output.frame_rate.map(Rational::reduced) {
            output.frame_rate = None;
        }
        starts.push(frame_count);
        frame_count = frame_count
            .checked_add(info.frame_count)
            .ok_or_else(|| invalid("together they have too many frames".to_owned()))?;
    }
    output.frame_count = frame_count;
    Ok(Clip::from_filter(clips, Splice { output, starts }))
}

fn invalid(reason: String) -> Error {
    Error::InvalidArgument {
        filter: NAME,
        argument: "clips",
        reason,
    }
}

struct Splice {
    output: ClipInfo,
    /// The output frame at which each input begins.
    starts: Vec<usize>,
}

impl Splice {
    /// Which input holds output frame `n`, and which of its frames that is.
    fn locate(&self, n: usize) -> (usize, usize) {
        let input = self.starts.partition_point(|start| *start <= n) - 1;
        (input, n - self.starts[input])
    }

    /// The properties of output frame `n`, which has those of `source` now.
    fn properties(&self, n: usize, source: &FrameProperties) -> FrameProperties {
        let mut properties = source.clone();
        // The inputs' own times would overlap or jump.
        properties.timestamp = self.output.frame_rate.and_then(|rate| time_of(n, rate));
        properties
    }
}

impl Filter for Splice {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let (input, frame) = self.locate(n);
        requests.frame(input, frame);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let (input, frame) = self.locate(n);
        let source = inputs.get(input, frame)?;
        Ok(source.with_properties(self.properties(n, source.properties())))
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Splice {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let (input, frame) = self.locate(n);
        let source = inputs.get(input, frame)?;
        Ok(GpuWork::same(
            &source,
            self.properties(n, source.properties()),
        ))
    }

    fn only_passes_frames_on(&self) -> bool {
        true
    }
}

/// When frame `n` is shown, in seconds. `None` if the fraction is too large.
pub(crate) fn time_of(n: usize, rate: Rational) -> Option<Rational> {
    let numerator = i64::try_from(n).ok()?.checked_mul(rate.denominator)?;
    Rational::new(numerator, rate.numerator).reduced()
}

//! Playing frames in another order, or at another rate.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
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

use crate::splice;

/// A frame of one of several clips, for [`rearrange`](crate::FiltersExt::rearrange).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pick {
    clip: usize,
    frame: usize,
}

impl Pick {
    /// Both count from 0. Clip 0 is the one that `rearrange` is called on, and the others
    /// follow.
    #[must_use]
    pub fn new(clip: usize, frame: usize) -> Self {
        Self { clip, frame }
    }
}

struct Rearranged<C> {
    name: &'static str,
    output: ClipInfo,
    choose: C,
    /// Of two frames that follow each other, and of the fields in one.
    order: Order,
}

/// Which way time goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Order {
    Forwards,
    Backwards,
}

/// There is at least one clip. The result has the frame rate `frame_rate`.
fn rearranged(
    name: &'static str,
    clips: Vec<Clip>,
    frame_count: usize,
    frame_rate: Option<Rational>,
    order: Order,
    choose: impl Fn(usize) -> Pick + Send + Sync + 'static,
) -> Result<Clip> {
    let mut output = clips[0].info().clone();
    for (number, clip) in clips.iter().enumerate() {
        if clip.info().shape() != output.shape() {
            return Err(Error::InvalidArgument {
                filter: name,
                argument: "others",
                reason: format!(
                    "clip {number}, counted from 0, has the format {:?}, but the first has {:?}",
                    clip.info().shape(),
                    output.shape()
                ),
            });
        }
    }
    output.frame_count = frame_count;
    output.frame_rate = frame_rate;
    output.validate()?;
    let filter = Rearranged {
        name,
        output,
        choose,
        order,
    };
    Ok(Clip::from_filter(clips, filter))
}

pub(crate) fn rearrange(
    clips: Vec<Clip>,
    frame_count: usize,
    choose: impl Fn(usize) -> Pick + Send + Sync + 'static,
) -> Result<Clip> {
    let frame_rate = clips[0].info().frame_rate;
    rearranged(
        "rearrange",
        clips,
        frame_count,
        frame_rate,
        Order::Forwards,
        choose,
    )
}

pub(crate) fn reverse(clip: Clip) -> Result<Clip> {
    let (count, rate) = (clip.info().frame_count, clip.info().frame_rate);
    let choose = move |n| Pick::new(0, count - 1 - n);
    rearranged("reverse", vec![clip], count, rate, Order::Backwards, choose)
}

pub(crate) fn interleave(clips: Vec<Clip>) -> Result<Clip> {
    const NAME: &str = "interleave";
    let invalid = |reason| Error::InvalidArgument {
        filter: NAME,
        argument: "others",
        reason,
    };
    let info = clips[0].info().clone();
    for (number, clip) in clips.iter().enumerate() {
        let count = clip.info().frame_count;
        if count != info.frame_count {
            return Err(invalid(format!(
                "clip {number}, counted from 0, has {count} frames, but the first has {}",
                info.frame_count
            )));
        }
    }
    let count = clips.len();
    let frames = info.frame_count.checked_mul(count);
    let frames = frames.ok_or_else(|| invalid("there are too many frames".to_owned()))?;
    let has_one_rate = clips
        .iter()
        .all(|clip| clip.info().frame_rate == info.frame_rate);
    let rate = info.frame_rate.filter(|_| has_one_rate);
    let rate = rate.and_then(|rate| scaled(rate, count, 1));
    let choose = move |n| Pick::new(n % count, n / count);
    rearranged(NAME, clips, frames, rate, Order::Forwards, choose)
}

pub(crate) fn select_every(clip: Clip, cycle: usize, offsets: &[usize]) -> Result<Clip> {
    const NAME: &str = "select_every";
    let invalid = |argument, reason: String| Error::InvalidArgument {
        filter: NAME,
        argument,
        reason,
    };
    if cycle == 0 {
        return Err(invalid("cycle", "it is 0".to_owned()));
    }
    if let Some(offset) = offsets.iter().find(|&&offset| offset >= cycle) {
        let reason = format!("{offset} is not below the cycle, which is {cycle}");
        return Err(invalid("offsets", reason));
    }
    let count = clip.info().frame_count;
    let (cycles, rest) = (count / cycle, count % cycle);
    let offsets = offsets.to_vec();
    let last: Vec<usize> = offsets
        .iter()
        .copied()
        .filter(|&offset| offset < rest)
        .collect();
    let frames = cycles
        .checked_mul(offsets.len())
        .and_then(|frames| frames.checked_add(last.len()))
        .filter(|&frames| frames > 0)
        .ok_or_else(|| invalid("offsets", "they select no frame, or too many".to_owned()))?;
    let rate = clip.info().frame_rate;
    let rate = rate.and_then(|rate| scaled(rate, offsets.len(), cycle));
    let choose = move |n: usize| {
        let (group, place) = (n / offsets.len(), n % offsets.len());
        let offsets = if group < cycles { &offsets } else { &last };
        Pick::new(0, group * cycle + offsets[place])
    };
    rearranged(NAME, vec![clip], frames, rate, Order::Forwards, choose)
}

pub(crate) fn set_frame_rate(clip: Clip, rate: Rational) -> Result<Clip> {
    const NAME: &str = "set_frame_rate";
    if rate.numerator <= 0 || rate.denominator <= 0 {
        return Err(Error::InvalidArgument {
            filter: NAME,
            argument: "rate",
            reason: format!(
                "it is {}/{}, but has to be above 0",
                rate.numerator, rate.denominator
            ),
        });
    }
    let count = clip.info().frame_count;
    let choose = |n| Pick::new(0, n);
    rearranged(NAME, vec![clip], count, Some(rate), Order::Forwards, choose)
}

/// `None` if that does not fit.
fn scaled(rate: Rational, times: usize, parts: usize) -> Option<Rational> {
    let numerator = rate.numerator.checked_mul(i64::try_from(times).ok()?)?;
    let denominator = rate.denominator.checked_mul(i64::try_from(parts).ok()?)?;
    Rational::new(numerator, denominator).reduced()
}

impl<C> Rearranged<C> {
    /// The properties of output frame `n`, which has those of `source` now.
    fn properties(&self, n: usize, source: &FrameProperties) -> FrameProperties {
        let mut properties = source.clone();
        let rate = self.output.frame_rate;
        if self.order == Order::Backwards {
            properties.field_order = match source.field_order {
                FieldOrder::TopFirst => FieldOrder::BottomFirst,
                FieldOrder::BottomFirst => FieldOrder::TopFirst,
                other => other,
            };
        }
        properties.timestamp = rate.and_then(|rate| splice::time_of(n, rate));
        if let Some(rate) = rate {
            properties.duration = splice::time_of(1, rate);
        }
        properties
    }
}

impl<C: Fn(usize) -> Pick + Send + Sync + 'static> Filter for Rearranged<C> {
    fn name(&self) -> &'static str {
        self.name
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        let Pick { clip, frame } = (self.choose)(n);
        requests.frame(clip, frame);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let Pick { clip, frame } = (self.choose)(n);
        let source = inputs.get(clip, frame)?;
        Ok(source.with_properties(self.properties(n, source.properties())))
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl<C: Fn(usize) -> Pick + Send + Sync + 'static> GpuFilter for Rearranged<C> {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let Pick { clip, frame } = (self.choose)(n);
        let source = inputs.get(clip, frame)?;
        let properties = self.properties(n, source.properties());
        Ok(GpuWork::same(&source, properties))
    }

    fn only_passes_frames_on(&self) -> bool {
        true
    }
}

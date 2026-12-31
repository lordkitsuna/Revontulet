//! What both measures ask of the clips they compare.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;

/// The fewest rows and columns that a picture can have.
pub(crate) const LEAST_SIDE: usize = 8;

/// Pictures with larger samples, or with some that are no numbers, get no result. White is 1.
/// Otherwise, some of them would look perfect, as comparing with such numbers says nothing.
pub(crate) const LARGEST_SAMPLE: f32 = 1e6;

/// The inputs in their order, by their names in messages.
const INPUTS: [&str; 2] = ["clip", "original"];

/// Fails if the clips differ in format, size or length.
pub(crate) fn check_alike(name: &'static str, clip: &Clip, original: &Clip) -> Result<()> {
    let (info, original_info) = (clip.info(), original.info());
    if (original_info.shape(), original_info.frame_count) == (info.shape(), info.frame_count) {
        return Ok(());
    }
    Err(Error::InvalidArgument {
        filter: name,
        argument: INPUTS[1],
        reason: format!(
            "it has {} frames of {:?}, but the clip has {} of {:?}",
            original_info.frame_count,
            original_info.shape(),
            info.frame_count,
            info.shape()
        ),
    })
}

/// Fails if the filter `name` cannot compare the clips, which have to be RGB in linear light.
pub(crate) fn check_clips(name: &'static str, clip: &Clip, original: &Clip) -> Result<()> {
    check_alike(name, clip, original)?;
    let invalid = |argument, reason: String| {
        Err(Error::InvalidArgument {
            filter: name,
            argument,
            reason,
        })
    };
    let info = clip.info();
    if (info.sample, info.layout) != (SampleFormat::F32, PlaneLayout::Rgb) {
        return invalid(
            INPUTS[0],
            format!(
                "it is {:?} in {:?}, but has to be RGB in floats: convert it first",
                info.layout, info.sample
            ),
        );
    }
    if info.width < LEAST_SIDE || info.height < LEAST_SIDE {
        return invalid(
            INPUTS[0],
            format!(
                "it is {} by {}, and 8 by 8 is the least",
                info.width, info.height
            ),
        );
    }
    Ok(())
}

/// Fails if a frame does not state what the measures in linear light need. `frames` are those of
/// both inputs.
pub(crate) fn check_frames(name: &'static str, frames: [&FrameProperties; 2]) -> Result<()> {
    check_fields(name, frames)?;
    refuse(name, frames, refusal)
}

/// Fails if a frame is interlaced.
pub(crate) fn check_fields(name: &'static str, frames: [&FrameProperties; 2]) -> Result<()> {
    refuse(name, frames, |properties| {
        let is_interlaced = matches!(
            properties.field_order,
            FieldOrder::TopFirst | FieldOrder::BottomFirst
        );
        let reason = "it is interlaced, so its frames hold two moments: deinterlace it first";
        is_interlaced.then(|| reason.to_owned())
    })
}

fn refuse(
    name: &'static str,
    frames: [&FrameProperties; 2],
    reason: impl Fn(&FrameProperties) -> Option<String>,
) -> Result<()> {
    for (properties, argument) in frames.into_iter().zip(INPUTS) {
        if let Some(reason) = reason(properties) {
            return Err(Error::InvalidArgument {
                filter: name,
                argument,
                reason,
            });
        }
    }
    Ok(())
}

fn refusal(properties: &FrameProperties) -> Option<String> {
    let colour = &properties.colour;
    if colour.transfer != TransferFunction::Linear {
        Some(format!(
            "it has to be in linear light, but states {:?}: convert it first",
            colour.transfer
        ))
    } else if colour.primaries != ColourPrimaries::Bt709 {
        Some(format!(
            "it needs the primaries of BT.709, but states {:?}: convert it first",
            colour.primaries
        ))
    } else {
        None
    }
}

pub(crate) fn request(n: usize, requests: &mut Requests) {
    for input in 0..INPUTS.len() {
        requests.frame(input, n);
    }
}

/// The clip of scores: one sample for each frame.
pub(crate) fn scores_of(clip: &Clip) -> ClipInfo {
    let mut info = clip.info().clone();
    info.layout = PlaneLayout::Grey;
    info.width = 1;
    info.height = 1;
    info
}

/// A result has the time of its frame, and nothing else of it.
pub(crate) fn stated(source: &FrameProperties) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.timestamp = source.timestamp;
    properties.duration = source.duration;
    properties
}

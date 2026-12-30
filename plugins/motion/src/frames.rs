//! What the search and the filters ask of frames.

use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::Result;

/// The frame that is `offset` after `n`, if there is one.
pub(crate) fn other(n: usize, offset: isize, frame_count: usize) -> Option<usize> {
    let other = n.checked_add_signed(offset)?;
    (other < frame_count).then_some(other)
}

fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

/// Whether the numbers of another frame mean the same as the current one's.
pub(crate) fn can_be_mixed(other: &FrameProperties, current: &FrameProperties) -> bool {
    !is_interlaced(other) && other.colour == current.colour
}

pub(crate) fn refuse_interlaced(filter: &'static str, properties: &FrameProperties) -> Result<()> {
    if is_interlaced(properties) {
        return Err(Error::InvalidArgument {
            filter,
            argument: "clip",
            reason: "it is interlaced, so its frames hold two moments: deinterlace it first"
                .to_owned(),
        });
    }
    Ok(())
}

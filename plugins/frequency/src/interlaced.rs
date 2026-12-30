//! Frames whose rows belong to two moments.

use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::Result;

pub(crate) fn is_interlaced(properties: &FrameProperties) -> bool {
    matches!(
        properties.field_order,
        FieldOrder::TopFirst | FieldOrder::BottomFirst
    )
}

/// An error if the frame is interlaced. `filter` is the name of the filter.
pub(crate) fn refuse(filter: &'static str, properties: &FrameProperties) -> Result<()> {
    if is_interlaced(properties) {
        return Err(Error::InvalidArgument {
            filter,
            argument: "clip",
            reason: "it is interlaced, so rows of two moments would be mixed".to_owned(),
        });
    }
    Ok(())
}

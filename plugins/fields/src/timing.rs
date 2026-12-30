//! Which frame and which of its fields each frame of a deinterlaced clip shows.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::Result;

use crate::times;
use crate::times::Moment;

pub(crate) struct Timing {
    /// The name of the filter.
    name: &'static str,
    pub input: ClipInfo,
    pub output: ClipInfo,
    both_fields: bool,
    order: FieldOrder,
}

/// What to do with a frame.
pub(crate) struct Task {
    /// The frame to read.
    pub number: usize,
    pub moment: Moment,
    /// Whether even or odd rows are missing: 0 or 1. `None` leaves the frame as it is.
    pub missing: Option<usize>,
    pub properties: FrameProperties,
}

impl Timing {
    /// Fails if the settings or the guide do not fit.
    pub(crate) fn try_new(
        name: &'static str,
        input: &ClipInfo,
        both_fields: bool,
        order: FieldOrder,
        guide: Option<&Clip>,
    ) -> Result<Self> {
        let invalid = |argument, reason: &str| Error::InvalidArgument {
            filter: name,
            argument,
            reason: reason.to_owned(),
        };
        if order == FieldOrder::Progressive {
            return Err(invalid(
                "order",
                "progressive frames have no fields to separate",
            ));
        }
        let mut output = input.clone();
        if both_fields {
            output.frame_count = input
                .frame_count
                .checked_mul(2)
                .ok_or_else(|| invalid("clip", "it is too long for twice as many frames"))?;
            output.frame_rate = input
                .frame_rate
                .and_then(|rate| times::multiplied(rate, 2, 1));
        }
        if let Some(info) = guide.map(Clip::info)
            && (info.shape() != output.shape() || info.frame_count != output.frame_count)
        {
            let reason = format!(
                "it needs the clip's format and size, and {} frames like the result",
                output.frame_count
            );
            return Err(invalid("guide", &reason));
        }
        Ok(Self {
            name,
            input: input.clone(),
            output,
            both_fields,
            order,
        })
    }

    /// Frame `n` of the output is made from this one, at this moment.
    pub(crate) fn origin(&self, n: usize) -> (usize, Moment) {
        if self.both_fields {
            (n / 2, Moment::of(n))
        } else {
            (n, Moment::First)
        }
    }

    pub(crate) fn task(&self, n: usize, found: &FrameProperties) -> Result<Task> {
        let (number, moment) = self.origin(n);
        let order = match self.order {
            FieldOrder::Unspecified => found.field_order,
            order => order,
        };
        let missing =
            match (order, moment) {
                (FieldOrder::Progressive, _) => None,
                (FieldOrder::TopFirst, Moment::First)
                | (FieldOrder::BottomFirst, Moment::Second) => Some(1),
                (FieldOrder::BottomFirst, Moment::First)
                | (FieldOrder::TopFirst, Moment::Second) => Some(0),
                _ => {
                    return Err(Error::InvalidArgument {
                        filter: self.name,
                        argument: "order",
                        reason: format!("frame {number} does not state its field_order, so set it"),
                    });
                }
            };
        let mut properties = found.clone();
        properties.field_order = FieldOrder::Progressive;
        if self.both_fields {
            times::halve(&mut properties, moment, self.input.frame_rate);
        }
        Ok(Task {
            number,
            moment,
            missing,
            properties,
        })
    }
}

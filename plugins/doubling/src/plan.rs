//! What to do for each frame.

use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;

use crate::Field;
use crate::Rows;
use crate::kept::Content;
use crate::times;
use crate::times::Moment;

pub(crate) struct Plan {
    /// The name of the filter.
    name: &'static str,
    input: ClipInfo,
    pub output: ClipInfo,
    rows: Rows,
}

/// What to do with a frame.
pub(crate) struct Task {
    /// The rows that are there. `None` leaves the frame as it is.
    pub kept: Option<Field>,
    pub properties: FrameProperties,
}

impl Plan {
    /// Fails if the clip does not fit.
    pub(crate) fn try_new(name: &'static str, input: &ClipInfo, rows: &Rows) -> Result<Self> {
        let invalid = |argument, reason: String| Error::InvalidArgument {
            filter: name,
            argument,
            reason,
        };
        input.validate()?;
        let mut output = input.clone();
        if let Rows::Doubled(_) = rows {
            if input.layout == PlaneLayout::Yuv420 && !input.height.is_multiple_of(2) {
                let reason = format!("its height is {}, which is odd in 4:2:0", input.height);
                return Err(invalid("clip", reason));
            }
            // No overflow: the result is checked against the largest height.
            output.height = input.height.saturating_mul(2);
            output.validate()?;
        } else if let Rows::DoubledWidth(_) = rows {
            let is_narrow = matches!(input.layout, PlaneLayout::Yuv420 | PlaneLayout::Yuv422);
            if is_narrow && !input.width.is_multiple_of(2) {
                let reason = format!(
                    "its width is {}, which is odd in {:?}",
                    input.width, input.layout
                );
                return Err(invalid("clip", reason));
            }
            output.width = input.width.saturating_mul(2);
            output.validate()?;
        } else {
            // The planes of 4:2:0 with half the height need an even one themselves.
            let changes_chroma = match rows {
                Rows::Replaced { planes, .. } => planes[1] || planes[2],
                _ => true,
            };
            let is_low = input.layout == PlaneLayout::Yuv420 && changes_chroma;
            let step = if is_low { 4 } else { 2 };
            if !input.height.is_multiple_of(step) {
                let reason = format!("its height is {}, no multiple of {step}", input.height);
                return Err(invalid("clip", reason));
            }
        }
        if let Rows::Deinterlaced { order, both_fields } = *rows {
            if order == FieldOrder::Progressive {
                let reason = "progressive frames have no fields to separate".to_owned();
                return Err(invalid("rows", reason));
            }
            if both_fields {
                let twice = input.frame_count.checked_mul(2);
                output.frame_count = twice.ok_or_else(|| {
                    let reason = "it is too long for twice as many frames".to_owned();
                    invalid("clip", reason)
                })?;
                let rate = input.frame_rate;
                output.frame_rate = rate.and_then(|rate| times::multiplied(rate, 2, 1));
            }
        }
        Ok(Self {
            name,
            input: input.clone(),
            output,
            rows: rows.clone(),
        })
    }

    pub(crate) fn content(&self) -> Content {
        Content::of(&self.rows)
    }

    /// Whether a plane changes at all.
    pub(crate) fn changes(&self, plane: usize) -> bool {
        match self.rows {
            Rows::Replaced { planes, .. } => planes[plane],
            _ => true,
        }
    }

    fn has_both_fields(&self) -> bool {
        let Rows::Deinterlaced { both_fields, .. } = self.rows else {
            return false;
        };
        both_fields
    }

    /// Frame `n` of the output is made from this one.
    pub(crate) fn origin(&self, n: usize) -> usize {
        if self.has_both_fields() { n / 2 } else { n }
    }

    /// How to make frame `n`, if its [`origin`](Self::origin) states `found`.
    pub(crate) fn task(&self, n: usize, found: &FrameProperties) -> Result<Task> {
        let mut properties = found.clone();
        properties.field_order = FieldOrder::Progressive;
        let kept = match self.rows {
            Rows::Replaced { kept, .. } => Some(kept),
            Rows::Doubled(field) | Rows::DoubledWidth(field) => {
                if matches!(
                    found.field_order,
                    FieldOrder::TopFirst | FieldOrder::BottomFirst
                ) {
                    return Err(Error::InvalidArgument {
                        filter: self.name,
                        argument: "clip",
                        reason: "it is interlaced, so rows of two moments would be mixed"
                            .to_owned(),
                    });
                }
                Some(field)
            }
            Rows::Deinterlaced { order, .. } => {
                let mut moment = Moment::First;
                if self.has_both_fields() && !n.is_multiple_of(2) {
                    moment = Moment::Second;
                }
                if self.has_both_fields() {
                    times::halve(&mut properties, moment, self.input.frame_rate);
                }
                self.shown(n, order, found.field_order, moment)?
            }
        };
        Ok(Task { kept, properties })
    }

    /// Refuses a frame of a guide that mixes rows of two moments, where the result does not.
    pub(crate) fn check_guide(&self, guide: &FrameProperties) -> Result<()> {
        let is_interlaced = matches!(
            guide.field_order,
            FieldOrder::TopFirst | FieldOrder::BottomFirst
        );
        if is_interlaced && !matches!(self.rows, Rows::Replaced { .. }) {
            return Err(Error::InvalidArgument {
                filter: self.name,
                argument: "guide",
                reason: "it is interlaced, but has to look like the result".to_owned(),
            });
        }
        Ok(())
    }

    /// The field that an interlaced frame shows first or second.
    fn shown(
        &self,
        n: usize,
        order: FieldOrder,
        stated: FieldOrder,
        moment: Moment,
    ) -> Result<Option<Field>> {
        let order = match order {
            FieldOrder::Unspecified => stated,
            order => order,
        };
        match (order, moment) {
            (FieldOrder::Progressive, _) => Ok(None),
            (FieldOrder::TopFirst, Moment::First) | (FieldOrder::BottomFirst, Moment::Second) => {
                Ok(Some(Field::Top))
            }
            (FieldOrder::BottomFirst, Moment::First) | (FieldOrder::TopFirst, Moment::Second) => {
                Ok(Some(Field::Bottom))
            }
            _ => Err(Error::InvalidArgument {
                filter: self.name,
                argument: "rows",
                reason: format!(
                    "frame {} does not state its field_order, so set it",
                    self.origin(n)
                ),
            }),
        }
    }
}

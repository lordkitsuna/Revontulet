//! Which rows a filter fills in.

use revontulet_api::FieldOrder;

/// One half of the rows of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeptField {
    /// The rows 0, 2, 4 and so on.
    Top,
    /// The rows 1, 3, 5 and so on.
    Bottom,
}

/// Which rows a filter fills in, from those between them.
///
/// Each field needs as many rows as the other in all planes that change. So the height has to
/// be a multiple of 2, or of 4 in 4:2:0 unless only the first plane changes. For `Doubled` it
/// only has to be even in 4:2:0, and for `DoubledWidth` the width in 4:2:0 and 4:2:2.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FilledRows {
    /// Makes frames of twice the height. The clip's rows become this field.
    ///
    /// The picture is then not quite where it was: by a quarter of one of the clip's
    /// rows too high with `Top`, and too low with `Bottom`.
    Doubled(KeptField),
    /// Makes frames of twice the width, as `Doubled` makes them twice as high. The clip's
    /// columns become the columns 0, 2, 4 and so on with `Top`, and the others with `Bottom`.
    DoubledWidth(KeptField),
    /// Keeps one field of each frame and makes the other one anew. This smooths jagged
    /// edges.
    #[non_exhaustive]
    Replaced {
        /// The field that stays.
        kept: KeptField,
        /// The planes to change. The others stay as they are.
        planes: [bool; 3],
    },
    /// Turns the fields of interlaced frames into full frames.
    #[non_exhaustive]
    Deinterlaced {
        /// Which field comes first. `Unspecified` goes by what each frame states, and
        /// leaves progressive frames as they are. The others treat every frame as
        /// interlaced. `Progressive` is an error.
        order: FieldOrder,
        /// Whether to make a frame of each field, so twice as many. If not, the second
        /// field is lost.
        both_fields: bool,
    },
}

impl FilledRows {
    /// [`FilledRows::Replaced`]: keeps this field in the planes to change, and makes the other one
    /// anew.
    #[must_use]
    pub const fn replaced(kept: KeptField, planes: [bool; 3]) -> Self {
        Self::Replaced { kept, planes }
    }

    /// [`FilledRows::Deinterlaced`] with a full frame of each field, so twice as many. `order` says
    /// which field comes first, and `Unspecified` goes by what each frame states.
    #[must_use]
    pub const fn of_both_fields(order: FieldOrder) -> Self {
        Self::Deinterlaced {
            order,
            both_fields: true,
        }
    }

    /// [`FilledRows::Deinterlaced`] with a full frame of the first field of each frame. The second one
    /// is lost. `order` says which comes first, and `Unspecified` goes by what each frame states.
    #[must_use]
    pub const fn of_first_fields(order: FieldOrder) -> Self {
        Self::Deinterlaced {
            order,
            both_fields: false,
        }
    }
}

/// The bottom field of all planes is made anew.
impl Default for FilledRows {
    fn default() -> Self {
        Self::Replaced {
            kept: KeptField::Top,
            planes: [true; 3],
        }
    }
}

impl KeptField {
    /// Its first row in the frame.
    pub(crate) fn first_row(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Bottom => 1,
        }
    }
}

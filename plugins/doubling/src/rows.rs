//! Which rows a filter fills in.

use revontulet_api::FieldOrder;

/// One half of the rows of a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Field {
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
pub enum Rows {
    /// Makes frames of twice the height. The clip's rows become this field.
    ///
    /// The picture is then not quite where it was: by a quarter of one of the clip's
    /// rows too high with `Top`, and too low with `Bottom`.
    Doubled(Field),
    /// Makes frames of twice the width, as `Doubled` makes them twice as high. The clip's
    /// columns become the columns 0, 2, 4 and so on with `Top`, and the others with `Bottom`.
    DoubledWidth(Field),
    /// Keeps one field of each frame and makes the other one anew. This smooths jagged
    /// edges.
    Replaced {
        /// The field that stays.
        kept: Field,
        /// The planes to change. The others stay as they are.
        planes: [bool; 3],
    },
    /// Turns the fields of interlaced frames into full frames.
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

/// The bottom field of all planes is made anew.
impl Default for Rows {
    fn default() -> Self {
        Self::Replaced {
            kept: Field::Top,
            planes: [true; 3],
        }
    }
}

impl Field {
    /// Its first row in the frame.
    pub(crate) fn first_row(self) -> usize {
        match self {
            Self::Top => 0,
            Self::Bottom => 1,
        }
    }
}

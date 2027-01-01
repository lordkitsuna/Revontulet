//! The rows of a plane that are there, without those to fill in.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;

use crate::FilledRows;
use crate::KeptField;

/// What the rows of a frame are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    /// Only the rows that are there.
    OneField,
    /// Also those to make anew.
    BothFields,
    /// Only the columns that are there. Everything is turned here, so that the filters see
    /// them as rows.
    Columns,
}

impl Content {
    pub(crate) fn of(rows: &FilledRows) -> Self {
        match rows {
            FilledRows::Doubled(_) => Self::OneField,
            FilledRows::DoubledWidth(_) => Self::Columns,
            _ => Self::BothFields,
        }
    }
}

/// The rows of a plane that are there. Each missing row is between two of them, except for
/// one at the edge.
pub(crate) struct Kept<'frame, T> {
    pub rows: Vec<&'frame [T]>,
    /// Which rows of the finished plane they are.
    pub field: KeptField,
    /// The missing rows of a clip that shows what to make, if there is one.
    pub guide: Vec<&'frame [T]>,
}

impl<'frame, T: Sample> Kept<'frame, T> {
    pub(crate) fn read(
        frame: &'frame Frame,
        guide: Option<&'frame Frame>,
        plane: usize,
        field: KeptField,
        content: Content,
    ) -> Result<Self> {
        let rows = frame.rows::<T>(plane)?;
        let rows = if content == Content::BothFields {
            rows.skip(field.first_row()).step_by(2).collect()
        } else {
            rows.collect()
        };
        let guide = match guide {
            Some(guide) => {
                let missing = guide.rows::<T>(plane)?.skip(1 - field.first_row());
                missing.step_by(2).collect()
            }
            None => Vec::new(),
        };
        Ok(Self { rows, field, guide })
    }

    /// The four rows around a missing one: two above it and two below. At the edges the last one
    /// repeats.
    pub(crate) fn around(&self, missing: usize) -> [&'frame [T]; 4] {
        // Counted from two rows above the picture, so that no number is below 0.
        let first = missing + 1 - self.field.first_row();
        let row = |place: usize| self.rows[place.saturating_sub(2).min(self.rows.len() - 1)];
        [first, first + 1, first + 2, first + 3].map(row)
    }
}

/// The same for shaders.
///
/// - `kept(at)` reads the rows that are there, and `kept_size()` says how many samples
///   and rows those are. Beyond the edges the last sample repeats.
/// - `is_bottom()` says whether they are the bottom field.
///
/// The shader needs the source `plane` and the number `first_row`: see
/// [`first_row`](KeptField::first_row).
pub(crate) fn text(content: Content) -> &'static str {
    match content {
        Content::OneField => {
            "
fn kept_size() -> vec2<i32> { return plane_size(); }
fn kept(at: vec2<i32>) -> f32 { return plane(at); }
fn is_bottom() -> bool { return first_row() > 0.5; }
"
        }
        Content::BothFields => {
            "
fn kept_size() -> vec2<i32> { return plane_size() / vec2(1, 2); }
fn kept(at: vec2<i32>) -> f32 {
    let row = clamp(at.y, 0, kept_size().y - 1);
    return plane(vec2(at.x, 2 * row + i32(first_row())));
}
fn is_bottom() -> bool { return first_row() > 0.5; }
"
        }
        Content::Columns => {
            "
fn kept_size() -> vec2<i32> { return plane_size().yx; }
fn kept(at: vec2<i32>) -> f32 { return plane(at.yx); }
fn is_bottom() -> bool { return first_row() > 0.5; }
"
        }
    }
}

/// The `pixel` of the shader that finishes a plane. The shader also needs a function `made`
/// for the samples of the missing rows, which are counted on their own.
pub(crate) fn finish(content: Content) -> String {
    let turned = if content == Content::Columns {
        "place.yx"
    } else {
        "place"
    };
    format!(
        "
fn pixel(place: vec2<i32>) -> f32 {{
    let at = {turned};
    let from_row = vec2(at.x, at.y >> 1u);
    if ((at.y & 1) == 1) == is_bottom() {{ return kept(from_row); }}
    return made(from_row);
}}
"
    )
}

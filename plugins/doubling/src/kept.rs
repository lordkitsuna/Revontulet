//! The rows of a plane that are there, without those to fill in.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;

use crate::Field;

/// What the rows of a frame are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    /// Only the rows that are there.
    OneField,
    /// Also those to make anew.
    BothFields,
}

/// The rows of a plane that are there. Each missing row is between two of them, except for
/// one at the edge.
pub(crate) struct Kept<'frame, T> {
    pub rows: Vec<&'frame [T]>,
    /// Which rows of the finished plane they are.
    pub field: Field,
}

impl<'frame, T: Sample> Kept<'frame, T> {
    pub(crate) fn read(
        frame: &'frame Frame,
        plane: usize,
        field: Field,
        content: Content,
    ) -> Result<Self> {
        let rows = frame.rows::<T>(plane)?;
        let rows = if content == Content::OneField {
            rows.collect()
        } else {
            rows.skip(field.first_row()).step_by(2).collect()
        };
        Ok(Self { rows, field })
    }
}

/// The same for shaders.
///
/// - `kept(at)` reads the rows that are there, and `kept_size()` says how many samples
///   and rows those are. Beyond the edges the last sample repeats.
/// - `is_bottom()` says whether they are the bottom field.
///
/// The shader needs the source `plane` and the number `first_row`: see
/// [`first_row`](Field::first_row).
pub(crate) fn text(is_doubled: bool) -> &'static str {
    if is_doubled {
        "
fn kept_size() -> vec2<i32> { return plane_size(); }
fn kept(at: vec2<i32>) -> f32 { return plane(at); }
fn is_bottom() -> bool { return first_row() > 0.5; }
"
    } else {
        "
fn kept_size() -> vec2<i32> { return plane_size() / vec2(1, 2); }
fn kept(at: vec2<i32>) -> f32 {
    let row = clamp(at.y, 0, kept_size().y - 1);
    return plane(vec2(at.x, 2 * row + i32(first_row())));
}
fn is_bottom() -> bool { return first_row() > 0.5; }
"
    }
}

/// The `pixel` of the shader that finishes a plane. The shader also needs a function `made`
/// for the samples of the missing rows, which are counted on their own.
pub(crate) const FINISH: &str = "
fn pixel(at: vec2<i32>) -> f32 {
    let from_row = vec2(at.x, at.y >> 1u);
    if ((at.y & 1) == 1) == is_bottom() { return kept(from_row); }
    return made(from_row);
}
";

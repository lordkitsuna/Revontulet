//! Comparing frames.

use revontulet_api::Frame;
use revontulet_api::Result;
use revontulet_api::Sample;

/// Describes the first difference between two frames in format, size,
/// properties or samples. `None` if they are equal. Floats must match bit for
/// bit, so that equal means equal.
#[must_use]
pub fn first_difference(left: &Frame, right: &Frame) -> Option<String> {
    if left.shape() != right.shape() {
        return Some(format!("{:?} is not {:?}", left.shape(), right.shape()));
    }
    if left.properties() != right.properties() {
        return Some(format!(
            "{:?} is not {:?}",
            left.properties(),
            right.properties()
        ));
    }
    for plane in 0..left.shape().layout.plane_count() {
        // Each plane is stored as exactly one of these types.
        let difference = in_plane::<u8>(left, right, plane, u32::from)
            .or_else(|_| in_plane::<u16>(left, right, plane, u32::from))
            .or_else(|_| in_plane::<f32>(left, right, plane, f32::to_bits));
        match difference {
            Ok(None) => {}
            Ok(found) => return found,
            Err(error) => return Some(format!("plane {plane} cannot be compared: {error}")),
        }
    }
    None
}

fn in_plane<T: Sample>(
    left: &Frame,
    right: &Frame,
    plane: usize,
    bits: fn(T) -> u32,
) -> Result<Option<String>> {
    for (y, (left, right)) in left
        .rows::<T>(plane)?
        .zip(right.rows::<T>(plane)?)
        .enumerate()
    {
        for (x, (left, right)) in left.iter().zip(right).enumerate() {
            let (left, right) = (bits(*left), bits(*right));
            if left != right {
                return Ok(Some(format!(
                    "plane {plane}, row {y}, column {x}: {left:#x} is not {right:#x}"
                )));
            }
        }
    }
    Ok(None)
}

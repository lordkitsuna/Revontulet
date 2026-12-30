//! What filters that look at blocks of a picture have in common.

use revontulet_api::Error;
use revontulet_api::Result;

/// How many samples in a row and a column one sample stands for after each pass that
/// looks for the largest.
pub(crate) const REDUCED_BY: usize = 16;

/// Fails unless both sides of a block are powers of 2 from 4 to 512.
pub(crate) fn check(filter: &'static str, width: usize, height: usize) -> Result<()> {
    for (argument, size) in [("block_width", width), ("block_height", height)] {
        if !(4..=512).contains(&size) || !size.is_power_of_two() {
            return Err(Error::InvalidArgument {
                filter,
                argument,
                reason: format!("it is {size}, but must be a power of 2 from 4 to 512"),
            });
        }
    }
    Ok(())
}

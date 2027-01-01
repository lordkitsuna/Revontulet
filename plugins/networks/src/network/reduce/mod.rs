//! Networks with attention: making a short list of steps from the long one in the file.
//!
//! Such a file cuts pictures into windows with many small steps, most of which only work out sizes.
//! They are followed here with frames of known sizes, which leaves the steps that change samples.

mod reducer;
mod scores;
mod tables;
mod view;

pub(super) use reducer::is_needed;
pub(super) use reducer::reduced;

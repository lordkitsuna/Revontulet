//! Test clips, comparisons and plugin tests.

#![forbid(unsafe_code)]

mod difference;
mod generated;
mod reference;

pub use difference::first_difference;
pub use generated::generated_clip;
pub use reference::render_frame;

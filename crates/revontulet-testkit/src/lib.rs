//! Test clips, comparisons and plugin tests.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod blend_previous;
mod checksum;
mod difference;
mod generated;
mod gpu;
#[cfg(doctest)]
mod guide;
mod painted;
mod reference;

pub use blend_previous::BlendPrevious;
pub use blend_previous::blend_previous;
pub use checksum::checksum;
pub use checksum::crc_32;
pub use difference::first_difference;
pub use generated::generated_clip;
pub use gpu::check_gpu;
pub use gpu::check_gpu_refuses;
pub use painted::Position;
pub use painted::painted_clip;
pub use reference::render_all;
pub use reference::render_frame;

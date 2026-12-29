//! Milestones 4 and 5: our own decoders decode the test clips exactly as FFmpeg
//! does, in order and out of order.

#![forbid(unsafe_code)]

mod common;
mod cpu_source;
mod vulkan_source;

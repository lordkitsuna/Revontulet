//! Runs the work of GPU filters.

pub(crate) mod failure;
mod picture;
mod pictures;
mod placement;
mod runner;
mod scratch;
mod shader_text;
mod shaders;
pub(crate) mod transfer;
mod work;

pub(crate) use runner::Gpu;

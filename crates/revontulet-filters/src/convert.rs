//! Changing the sample format, plane layout and colours.

mod colour_plan;
mod colour_step;
mod conversion;
mod converter;
mod curve;
mod dither;
mod matrix;
mod primaries;

pub use conversion::Conversion;
pub use dither::Dither;

pub(crate) use converter::convert;

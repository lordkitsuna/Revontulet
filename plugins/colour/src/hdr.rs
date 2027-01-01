//! From HDR to ordinary video. After version 7.360.1 of libplacebo (LGPL-2.1-or-later), with its
//! curves and its mappings of colours.
//!
//! - [`measured`]: how bright each frame is, as two samples.
//! - [`curve`]: averages that over the frames before, and makes a curve from it.
//! - [`tone`]: the curves to choose from.
//! - [`detail`]: how bright the surroundings of each sample are.
//! - [`gamut`]: a table of where each colour goes.
//! - [`mapping`]: the ways to choose that.
//! - [`mapped`]: applies all of them.

mod curve;
mod detail;
mod filter;
mod gamut;
mod light;
mod mapped;
mod mapping;
mod measured;
mod tone;

pub use detail::HdrDetail;
pub use filter::HdrBrightness;
pub use filter::HdrGamut;
pub use filter::HdrToSdrSettings;
pub(crate) use filter::hdr_to_sdr;
pub use mapping::HdrGamutMapping;
pub use tone::HdrToneCurve;

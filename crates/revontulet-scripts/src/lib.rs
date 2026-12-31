//! Filters that are put together from the built-in ones and from plugins.
//!
//! ```no_run
//! use revontulet_api::FieldOrder;
//! use revontulet_scripts::QtgmcSettings;
//! use revontulet_scripts::ScriptsExt;
//!
//! # fn deinterlace(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let smooth = clip.qtgmc(FieldOrder::TopFirst, &QtgmcSettings::default())?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod qtgmc;
mod scripts_ext;

pub use qtgmc::BackBlend;
pub use qtgmc::Lossless;
pub use qtgmc::QtgmcSettings;
pub use qtgmc::SharpenLimit;
pub use qtgmc::SourceMatch;
/// For [`QtgmcSettings::interpolation`].
pub use revontulet_doubling as doubling;
pub use scripts_ext::ScriptsExt;

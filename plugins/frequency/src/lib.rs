//! Filters that take a picture apart into frequencies, and change those. `wnnm` removes noise too,
//! but by what alike blocks share.
//!
//! ```no_run
//! use revontulet_frequency::DfttestSettings;
//! use revontulet_frequency::FrequencyExt;
//! use revontulet_frequency::Sigma;
//!
//! # fn clean(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut settings = DfttestSettings::default();
//! settings.sigma = Sigma::Same(4.0);
//! let clean = clip.dfttest(&settings)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod blocks;
mod bm3d;
mod complex;
mod dct_filter;
mod dfttest;
mod fourier;
mod frequency_ext;
mod interlaced;
mod plan;
mod plane;
mod settings;
mod shaders;
mod window;
mod wnnm;

pub use bm3d::Bm3dSettings;
pub use dct_filter::DctFilterSettings;
pub use frequency_ext::FrequencyExt;
pub use settings::DfttestSettings;
pub use settings::Rule;
pub use settings::Sigma;
pub use settings::SigmaPoint;
pub use window::Window;
pub use wnnm::WnnmSettings;

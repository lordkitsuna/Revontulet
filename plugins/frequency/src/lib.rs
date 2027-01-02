//! Filters that take a picture apart into frequencies, and change those. `wnnm` removes noise too,
//! but by what alike blocks share. `compress_blocks` does the damage that others are to remove.
//!
//! ```no_run
//! use revontulet_frequency::DfttestSettings;
//! use revontulet_frequency::FrequencyExt;
//! use revontulet_frequency::DfttestSigma;
//!
//! # fn clean(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut settings = DfttestSettings::default();
//! settings.sigma = DfttestSigma::Same(4.0);
//! let clean = clip.dfttest(&settings)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod block_codec;
mod blocks;
mod bm3d;
mod complex;
mod dct_filter;
mod dfttest;
mod fast_fourier;
mod fourier;
mod frequency_ext;
mod interlaced;
mod plan;
mod plane;
mod sealed;
mod settings;
mod shaders;
mod window;
mod wnnm;

pub use block_codec::BlockCodec;
pub use block_codec::CompressBlocksSettings;
pub use bm3d::Bm3dSettings;
pub use dct_filter::DctFilterSettings;
pub use frequency_ext::FrequencyExt;
pub use settings::DfttestRule;
pub use settings::DfttestSettings;
pub use settings::DfttestSigma;
pub use settings::DfttestSigmaPoint;
pub use window::DfttestWindow;
pub use wnnm::WnnmSettings;

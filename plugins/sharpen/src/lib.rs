//! Sharpening filters that avoid halos.
//!
//! ```no_run
//! use revontulet_sharpen::SharpenExt;
//! use revontulet_sharpen::WarpSharpSettings;
//!
//! # fn sharpen(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut settings = WarpSharpSettings::default();
//! settings.depth = 10;
//! let sharp = clip.warp_sharp(&settings)?.contrast_adaptive_sharpen(0.3)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod blur;
mod contrast_adaptive;
mod edge_mask;
mod near;
mod sealed;
mod sharpen_ext;
mod shrink;
mod step_filter;
mod warp;
mod warp_sharp;

pub use sharpen_ext::SharpenExt;
pub use warp_sharp::WarpBlur;
pub use warp_sharp::WarpChroma;
pub use warp_sharp::WarpSharpSettings;

//! Measures how much a clip differs from another in the eyes of people, as a plugin for
//! Revontulet.
//!
//! A measure is a clip with one sample in each frame:
//!
//! ```
//! use revontulet_api::Clip;
//! use revontulet_api::Result;
//! use revontulet_quality::QualityExt;
//!
//! /// Both have to be RGB in linear light.
//! fn scores(encoded: Clip, original: Clip) -> Result<Clip> {
//!     encoded.ssimulacra2(original)
//! }
//! ```
//!
//! Rendering a frame of it gives the score: `frame.rows::<f32>(0)` has one row with one number.
//!
//! `xpsnr` takes YUV or grey instead, and `ssim` and `gmsd` every format. They give such a number
//! for each plane.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod blur;
mod butteraugli;
mod compared;
mod gmsd;
mod passes;
mod picture;
mod planes;
mod quality_ext;
mod sealed;
mod ssim;
mod ssimulacra2;
mod xpsnr;

pub use butteraugli::ButteraugliResult;
pub use butteraugli::ButteraugliSettings;
pub use quality_ext::QualityExt;

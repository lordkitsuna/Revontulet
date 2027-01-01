//! Film grain, and removing the steps in smooth colour gradients.
//!
//! ```no_run
//! use revontulet_grain::DebandSettings;
//! use revontulet_grain::GrainExt;
//! use revontulet_grain::GrainSettings;
//!
//! # fn finish(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut grain = GrainSettings::default();
//! grain.strength = 0.6;
//! grain.luma_scaling = Some(10.0);
//! let clip = clip.deband(&DebandSettings::default())?.add_grain(&grain)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod brightness;
mod deband;
mod film_grain;
mod grain;
mod grain_ext;
mod grain_mask;
mod near;
mod random;
mod sealed;
mod step_filter;

pub use deband::DebandDetail;
pub use deband::DebandSamples;
pub use deband::DebandSettings;
pub use deband::DebandSlopes;
pub use film_grain::FilmGrainSettings;
pub use grain::GrainSettings;
pub use grain_ext::GrainExt;

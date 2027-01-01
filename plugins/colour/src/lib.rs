//! Changing colours and brightness.
//!
//! ```no_run
//! use revontulet_colour::ColourExt;
//! use revontulet_colour::TweakSettings;
//!
//! # fn warmer(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut settings = TweakSettings::default();
//! settings.saturation = 1.2;
//! let vivid = clip.tweak(&settings)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod balance;
mod blur;
mod clahe;
mod colour_ext;
mod extremes;
mod hdr;
mod levels;
mod near;
mod percentile;
mod recolour;
mod retinex;
mod sealed;
mod step_filter;
mod tone_map;
mod tweak;

pub use clahe::ClaheSettings;
pub use colour_ext::ColourExt;
pub use hdr::HdrBrightness;
pub use hdr::HdrDetail;
pub use hdr::HdrGamut;
pub use hdr::HdrGamutMapping;
pub use hdr::HdrToSdrSettings;
pub use hdr::HdrToneCurve;
pub use retinex::RetinexRgbSettings;
pub use retinex::RetinexSettings;
pub use tone_map::ToneCurve;
pub use tweak::TweakSettings;

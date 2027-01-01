//! Filters for interlaced video, as a plugin for Revontulet.
//!
//! ```
//! use revontulet_api::Clip;
//! use revontulet_api::Result;
//! use revontulet_fields::BwdifSettings;
//! use revontulet_fields::FieldsExt;
//!
//! fn smooth_motion(clip: Clip) -> Result<Clip> {
//!     clip.bwdif(&BwdifSettings::default())
//! }
//! ```
//!
//! All of them work on the GPU, and on the CPU where there is none.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod blocks;
mod bwdif;
mod decimate;
mod deinterlace;
mod field_match;
mod field_moves;
mod fields_ext;
mod levels;
mod nearby;
mod number;
mod rows;
mod sealed;
mod tdeint;
mod times;
mod timing;
mod wide;
mod yadif;

pub use decimate::DecimateSettings;
pub use deinterlace::BwdifSettings;
pub use deinterlace::YadifSettings;
pub use field_match::CombCheck;
pub use field_match::FieldMatchSettings;
pub use field_moves::FieldChoice;
pub use fields_ext::FieldsExt;
pub use tdeint::CombMetric;
pub use tdeint::TdeintAgreement;
pub use tdeint::TdeintContrast;
pub use tdeint::TdeintNeighbours;
pub use tdeint::TdeintSettings;

//! Filters for interlaced video, as a plugin for Revontulet.
//!
//! ```
//! use revontulet_api::Clip;
//! use revontulet_api::Result;
//! use revontulet_fields::DeinterlaceSettings;
//! use revontulet_fields::FieldsExt;
//!
//! fn smooth_motion(clip: Clip) -> Result<Clip> {
//!     clip.bwdif(&DeinterlaceSettings::default())
//! }
//! ```
//!
//! All of them work on the GPU, and on the CPU where there is none.

#![forbid(unsafe_code)]

mod bwdif;
mod deinterlace;
mod field_moves;
mod fields_ext;
mod nearby;
mod number;
mod times;
mod yadif;

pub use deinterlace::DeinterlaceSettings;
pub use field_moves::FieldChoice;
pub use fields_ext::FieldsExt;

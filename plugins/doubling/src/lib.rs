//! Filters that fill in every second row of a picture along its edges, as a plugin for
//! Revontulet. They enlarge, deinterlace, and smooth jagged edges.
//!
//! ```
//! use revontulet_api::Clip;
//! use revontulet_api::Result;
//! use revontulet_doubling::DoublingExt;
//! use revontulet_doubling::KeptField;
//! use revontulet_doubling::FilledRows;
//! use revontulet_doubling::SangnomSettings;
//!
//! fn twice_as_high(clip: Clip) -> Result<Clip> {
//!     let mut settings = SangnomSettings::default();
//!     settings.rows = FilledRows::Doubled(KeptField::Top);
//!     clip.sangnom(&settings)
//! }
//! ```
//!
//! All of them work on the GPU, and on the CPU where there is none.

#![forbid(unsafe_code)]

mod centred;
mod doubling_ext;
mod eedi2;
mod eedi3;
mod enlarged;
mod filled;
mod kept;
mod nnedi3;
mod plan;
mod rows;
mod sangnom;
mod sealed;
mod times;

pub use doubling_ext::DoublingExt;
pub use eedi2::Eedi2Settings;
pub use eedi3::Eedi3DirectionCheck;
pub use eedi3::Eedi3Settings;
pub use eedi3::Eedi3Strictness;
pub use enlarged::EnlargeSettings;
pub use enlarged::EnlargeSides;
pub use enlarged::Enlarger;
pub use nnedi3::Nnedi3Neurons;
pub use nnedi3::Nnedi3Prescreen;
pub use nnedi3::Nnedi3Settings;
pub use nnedi3::Nnedi3TrainedFor;
pub use nnedi3::Nnedi3Window;
pub use rows::FilledRows;
pub use rows::KeptField;
pub use sangnom::SangnomSettings;

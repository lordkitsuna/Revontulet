//! Classic smoothing filters: each makes a sample from the ones around it, in
//! the same frame or in those before and after.
//!
//! ```no_run
//! use revontulet_smooth::SmoothExt;
//!
//! # fn smooth(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let clean = clip.remove_grain(&[2, 1])?.temporal_median(1)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]

mod average_frames;
mod bilateral;
mod clense;
mod flux_smooth;
mod limit_change;
mod median;
mod near;
mod neighbours;
mod point_filter;
mod remove_grain;
mod repair;
mod smooth_ext;
mod temporal_median;
mod temporal_smooth;
mod vertical_cleaner;

pub use clense::ClenseFrames;
pub use limit_change::LimitChangeSettings;
pub use smooth_ext::SmoothExt;
pub use temporal_smooth::TemporalSmoothSettings;

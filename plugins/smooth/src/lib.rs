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
#![warn(missing_docs)]

mod average_frames;
mod bilateral;
mod clense;
mod degrain_median;
mod dot_crawl;
mod flux_smooth;
mod interquartile_mean;
mod limit_change;
mod median;
mod near;
mod neighbours;
mod point_filter;
mod ranks;
mod remove_grain;
mod repair;
mod sealed;
mod smart_median;
mod smooth_ext;
mod temporal_median;
mod temporal_repair;
mod temporal_smooth;
mod vertical_cleaner;

pub use bilateral::BilateralSettings;
pub use clense::ClenseFrames;
pub use degrain_median::DegrainMedianSettings;
pub use dot_crawl::DotCrawlSettings;
pub use flux_smooth::FluxSmoothSettings;
pub use limit_change::LimitChangeSettings;
pub use smart_median::SmartMedianSettings;
pub use smooth_ext::SmoothExt;
pub use temporal_repair::TemporalRepairMode;
pub use temporal_smooth::TemporalSmoothSettings;

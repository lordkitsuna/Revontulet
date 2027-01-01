//! Finding edges, and removing those that come from compression.
//!
//! ```no_run
//! use revontulet_edges::DeblockSettings;
//! use revontulet_edges::EdgeMaskSettings;
//! use revontulet_edges::EdgesExt;
//!
//! # fn clean(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let clip = clip.deblock(&DeblockSettings::default())?;
//! let mask = clip.edge_mask(&EdgeMaskSettings::default())?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod block_edges;
mod blur;
mod connect;
mod deblock;
mod edge_mask;
mod edges_ext;
mod gradient;
mod mosquito_noise;
mod near;
mod sealed;
mod step_filter;

pub use deblock::DeblockSettings;
pub use edge_mask::CannySettings;
pub use edge_mask::EdgeMaskSettings;
pub use edges_ext::EdgesExt;
pub use gradient::EdgeOperator;
pub use mosquito_noise::MosquitoNoiseSettings;

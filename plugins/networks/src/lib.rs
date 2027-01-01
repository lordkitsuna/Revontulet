//! Filters that remove noise and the edges of blocks, or double the size, with trained neural
//! networks. Others run from files of ONNX.
//!
//! The trained numbers are not part of this plugin: download them once, and name the file.
//!
//! ```no_run
//! use revontulet_networks::FfdnetSettings;
//! use revontulet_networks::NetworksExt;
//! use revontulet_networks::NetworkWeights;
//!
//! # fn clean(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let weights = NetworkWeights::open("ffdnet_color.pth")?;
//! let clean = clip.ffdnet(&weights, &FfdnetSettings::default())?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod filter;
mod network;
mod network_model;
mod networks_ext;
mod sealed;
mod settings;
mod shaders;
mod store;
mod tiles;
mod weights;

pub use network_model::NetworkModel;
pub use networks_ext::NetworksExt;
pub use settings::DpirSettings;
pub use settings::DpirTask;
pub use settings::FfdnetSettings;
pub use settings::RunNetworkSettings;
pub use weights::NetworkWeights;

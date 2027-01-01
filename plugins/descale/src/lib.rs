//! Undoing an enlargement, to get back the picture that was enlarged.
//!
//! ```no_run
//! use revontulet_descale::DescaleExt;
//! use revontulet_descale::DescaleKernel;
//! use revontulet_descale::DescaleSettings;
//!
//! # fn native(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let mut settings = DescaleSettings::default();
//! settings.kernel = DescaleKernel::Bilinear;
//! let small = clip.descale(1280, 720, &settings)?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod descale;
mod descale_ext;
mod enlargement;
mod kernel;
mod samples;
mod sealed;
mod step_filter;
mod undone;

pub use descale::DescaleArea;
pub use descale::DescaleSettings;
pub use descale_ext::DescaleExt;
pub use enlargement::DescaleEdges;
pub use kernel::DescaleKernel;

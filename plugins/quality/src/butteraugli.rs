//! Butteraugli, by Jyrki Alakuijala, as in libjxl 0.13.
//!
//! Both pictures are turned into what the eye reports, and split into four bands, from slow
//! changes to the finest detail. Each band is compared in its own way, also along
//! lines in 12 or 16 directions. Where the original has much detail, errors count less, as nobody
//! sees them there. That gives a map of differences. A second one, of pictures half as large,
//! is mixed into it.

mod bands;
mod differences;
mod lines;
mod measure;
mod numbers;
mod settings;
mod shaders;

pub(crate) use measure::butteraugli;
pub use settings::ButteraugliResult;
pub use settings::ButteraugliSettings;

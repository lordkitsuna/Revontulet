//! Multi-scale Retinex. After Retinex by mawen1250 (GPL-3.0-or-later).

mod builder;
mod filter;
mod surroundings;

pub use filter::RetinexRgbSettings;
pub use filter::RetinexSettings;
pub(crate) use filter::retinex;
pub(crate) use filter::retinex_rgb;

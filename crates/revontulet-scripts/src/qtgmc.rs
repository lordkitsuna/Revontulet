//! QTGMC, after the version in vs-jetpack (MIT, Jaded-Encoding-Thaumaturgy). That goes back to
//! QTGMC by Vit and TempGaussMC by Didée.
//!
//! Every frame of the result belongs to one field, whose rows are in the source. The files here
//! call those its own rows. The others are filled in, and change from frame to frame, which is
//! the shimmer to remove. In full frames that shimmer, no row is an own one.

mod deinterlace;
mod noise;
mod own_rows;
#[cfg(test)]
mod painted;
mod search;
mod settings;
mod sharpen;
mod shimmer;

pub(crate) use deinterlace::qtgmc;
pub(crate) use deinterlace::remove_shimmer;
pub(crate) use deinterlace::repair_deinterlaced;
pub use settings::QtgmcBackBlend;
pub use settings::QtgmcLossless;
pub use settings::QtgmcNoise;
pub use settings::QtgmcNoiseRows;
pub use settings::QtgmcSettings;
pub use settings::QtgmcSharpenLimit;
pub use settings::QtgmcSourceMatch;
pub use settings::RepairDeinterlacedSettings;

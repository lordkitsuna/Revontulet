//! Deinterlacing by motion over many fields. After VapourSynth-TDeintMod
//! (GPL-2.0-or-later).

mod choice;
mod filter;
mod settings;
mod still;

pub use settings::CombMetric;
pub use settings::TdeintAgreement;
pub use settings::TdeintContrast;
pub use settings::TdeintNeighbours;
pub use settings::TdeintSettings;
pub(crate) use settings::tdeint;

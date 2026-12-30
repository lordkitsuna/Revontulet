//! Deinterlacing by motion over many fields. After VapourSynth-TDeintMod
//! (GPL-2.0-or-later).

mod choice;
mod filter;
mod settings;
mod still;

pub use settings::Agreement;
pub use settings::CombMetric;
pub use settings::Contrast;
pub use settings::Neighbours;
pub use settings::TdeintSettings;
pub(crate) use settings::tdeint;

//! Removing the frames that telecine repeats. After VDecimate of vivtc
//! (LGPL-2.1-or-later).
//!
//! Three filters follow each other: [`changes`] measures how much each frame differs from
//! the one before, [`cycles`] decides which frame of each cycle goes, and [`kept`] gives
//! the others. So each frame is measured once, though several need to know.

mod changes;
mod cycles;
mod kept;
mod settings;

pub use settings::DecimateSettings;
pub(crate) use settings::decimate;

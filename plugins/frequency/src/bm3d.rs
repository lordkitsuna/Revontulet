//! `bm3d`. After BM3DCPU of VapourSynth-BM3DCUDA (GPL-2.0-or-later, WolframRhodium).
//!
//! Two filters follow each other. [`groups`] finds blocks that look alike, in a frame and
//! the ones around it, and removes noise from each such group. Its frames hold what that
//! gives for all of these frames. [`added_up`] takes the parts for one frame from those of
//! the frames around it. So each frame's groups are made once, though several need them.

mod added_up;
mod cosines;
mod group;
mod groups;
mod matching;
mod plane;
mod settings;
mod shaders;

pub use settings::Bm3dSettings;
pub(crate) use settings::bm3d;

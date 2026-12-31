//! `bm3d`. After BM3DCPU of VapourSynth-BM3DCUDA (GPL-2.0-or-later, WolframRhodium).
//!
//! Two filters follow each other. [`groups`] finds blocks that look alike, in a frame and
//! the ones around it, and removes noise from each such group. Its frames hold what that
//! gives for all of these frames. [`added_up`] takes the parts for one frame from those of
//! the frames around it. So each frame's groups are made once, though several need them.
//!
//! `wnnm` takes the same way, but removes the noise of a group in another one, [`low_rank`].

mod added_up;
mod cosines;
mod group;
mod grouping;
mod groups;
mod low_rank;
mod low_rank_shaders;
mod matching;
mod plane;
mod settings;
mod shaders;

pub(crate) use grouping::Grouping;
pub(crate) use grouping::LowRank;
pub(crate) use grouping::Removal;
pub use settings::Bm3dSettings;
pub(crate) use settings::bm3d;

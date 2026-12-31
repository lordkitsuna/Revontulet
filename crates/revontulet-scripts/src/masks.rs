//! Pictures that are white where something is, for `merge`. After kagefunc (MIT, kageru).

mod dark_edges;
mod descale;
mod steps;
mod subtitles;

pub(crate) use dark_edges::dark_edge_mask;
pub(crate) use descale::descale_mask;
pub(crate) use steps::followed;
pub(crate) use steps::inflated;
pub(crate) use subtitles::fading_subtitle_mask;
pub(crate) use subtitles::subtitle_mask;

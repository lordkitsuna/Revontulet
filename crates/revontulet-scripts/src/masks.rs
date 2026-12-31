//! Pictures that are white where something is, for `merge`. After kagefunc (MIT, kageru) and
//! vs-jetpack (MIT).

mod area;
mod bright_text;
mod dark_edges;
mod descale;
mod detail;
mod ringing;
mod steps;
mod subtitles;
mod texture;

pub(crate) use area::area_mask;
pub(crate) use bright_text::bright_text_mask;
pub(crate) use dark_edges::dark_edge_mask;
pub(crate) use descale::descale_mask;
pub use detail::DetailEdges;
pub use detail::DetailMaskSettings;
pub(crate) use detail::detail_mask;
pub(crate) use detail::multi_detail_mask;
pub use ringing::RingingMaskSettings;
pub(crate) use ringing::ringing_mask;
pub(crate) use steps::followed;
pub(crate) use steps::inflated;
pub(crate) use subtitles::fading_subtitle_mask;
pub(crate) use subtitles::subtitle_mask;
pub use texture::TextureMaskSettings;
pub(crate) use texture::texture_mask;

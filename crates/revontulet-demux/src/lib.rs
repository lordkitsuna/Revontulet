//! Matroska, WebM and MP4 readers.
//!
//! [`VideoFile`] lists where every packet of the first video track is and when
//! it is shown, and reads packets in any order. Files that need more than that,
//! such as fragmented ones, are refused with a reason.

#![forbid(unsafe_code)]

mod byte_cursor;
mod demux_error;
mod matroska;
mod mp4;
mod video_file;
mod video_track;

pub use demux_error::DemuxError;
pub use video_file::VideoFile;
pub use video_track::Chromaticity;
pub use video_track::Codec;
pub use video_track::ContainerColour;
pub use video_track::ContentLight;
pub use video_track::MasteringDisplay;
pub use video_track::Packet;
pub use video_track::PixelSize;
pub use video_track::TimeBase;
pub use video_track::VideoTrack;

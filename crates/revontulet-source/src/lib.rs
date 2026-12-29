//! Video sources: decoder choice, CPU decoders and FFmpeg.
//!
//! [`open`] makes a clip from a video file. So far every file is decoded by the
//! user's FFmpeg.

#![forbid(unsafe_code)]

mod ffmpeg;
mod open;
mod source_settings;

pub use open::open;
pub use open::open_with;
pub use source_settings::Decoder;
pub use source_settings::FilmGrain;
pub use source_settings::IndexCache;
pub use source_settings::Indexing;
pub use source_settings::SourceSettings;

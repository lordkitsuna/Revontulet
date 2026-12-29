//! Decoding with the user's FFmpeg, run as a program.

mod arguments;
mod description;
mod ffmpeg_source;
mod frame_index;
mod frame_stream;
mod index_cache;
mod indexer;
mod pixel_format;
mod process;

pub(crate) use ffmpeg_source::FfmpegSource;

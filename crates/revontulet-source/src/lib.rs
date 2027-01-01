//! Video sources: decoder choice, CPU decoders and FFmpeg.
//!
//! [`open`] makes a clip from a video file. Files that Vulkan can decode are
//! decoded on the GPU, others on the CPU, and what is left by the user's FFmpeg.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod colour_codes;
mod cpu;
mod ffmpeg;
mod frame_index;
mod index_cache;
mod message;
mod open;
mod packet_format;
mod source_settings;
mod stream_description;
mod video_index;
mod video_packets;
mod vulkan;

pub use open::open;
pub use open::open_with;
pub use source_settings::Decoder;
pub use source_settings::FilmGrain;
pub use source_settings::IndexCache;
pub use source_settings::Indexing;
pub use source_settings::Messages;
pub use source_settings::SourceSettings;

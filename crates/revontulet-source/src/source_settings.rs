//! How a script wants a video file opened.

use std::path::PathBuf;

/// How to open a video file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SourceSettings {
    /// Which decoder to use.
    pub decoder: Decoder,
    /// What to do with film grain that the decoder is asked to add.
    pub film_grain: FilmGrain,
    /// How to list the frames of the file.
    pub indexing: Indexing,
    /// Where to keep the list of frames.
    pub index_cache: IndexCache,
    /// Where to say which decoder was chosen, and why.
    pub messages: Messages,
    /// The `ffmpeg` program. A bare name is looked up in `PATH`.
    pub ffmpeg: PathBuf,
    /// The `ffprobe` program. A bare name is looked up in `PATH`.
    pub ffprobe: PathBuf,
}

impl Default for SourceSettings {
    fn default() -> Self {
        Self {
            decoder: Decoder::default(),
            film_grain: FilmGrain::default(),
            indexing: Indexing::default(),
            index_cache: IndexCache::default(),
            messages: Messages::default(),
            ffmpeg: "ffmpeg".into(),
            ffprobe: "ffprobe".into(),
        }
    }
}

/// Which decoder to use. It stays the same for the whole file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Decoder {
    /// The first one that supports the file: Vulkan, then the CPU, then
    /// FFmpeg.
    #[default]
    Auto,
    /// The GPU, through Vulkan Video: progressive 4:2:0 H.264, HEVC, AV1 and
    /// VP9 in Matroska, WebM and MP4 files.
    Vulkan,
    /// Decoders written in Rust, on the CPU: H.264, HEVC, AV1 and VP9 in
    /// Matroska, WebM and MP4 files, VP8 and FFV1 in Matroska and WebM.
    Cpu,
    /// The user's FFmpeg.
    Ffmpeg,
}

/// What to do with film grain that a file asks the decoder to add. Some AV1,
/// H.264 and HEVC files do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FilmGrain {
    /// Add it, as a player would.
    #[default]
    Keep,
    /// Leave it out.
    Remove,
}

/// How to list the frames of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Indexing {
    /// Read the file's packets, which is fast. Decode the whole file only if
    /// the packets do not tell which frames come out.
    #[default]
    Auto,
    /// Always decode the whole file once. Slow, but right even for files whose
    /// packets are misleading. Only FFmpeg does this.
    Decode,
}

/// Where messages go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Messages {
    /// To standard error, one line for each opened file.
    #[default]
    Stderr,
    /// Nowhere.
    Off,
}

/// Where to keep the list of a file's frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum IndexCache {
    /// `revontulet/index` in the user's cache folder.
    #[default]
    UserFolder,
    /// This folder.
    Folder(PathBuf),
    /// Make the list again each time.
    Off,
}

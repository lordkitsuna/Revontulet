//! What scripts import: the public API, video sources, the built-in filters and
//! output as Y4M or frame by frame.
//!
//! A script is a small Rust program. This one cuts and resizes a video, and its
//! output goes to an encoder, such as `myscript | x264 --demuxer y4m -o out.264 -`:
//!
//! ```no_run
//! use revontulet::FiltersExt;
//! use revontulet::ResizeKernel;
//! use revontulet::Result;
//! use revontulet::WriteY4mExt;
//! use revontulet::source;
//!
//! fn main() -> Result<()> {
//!     source::open("video.mkv")?
//!         .trim(240..)?
//!         .crop(.., 140..940)?
//!         .resize(1280, 536, ResizeKernel::Spline36)?
//!         .write_y4m(std::io::stdout())
//! }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod frames;
mod gpus;
mod sealed;
mod write_y4m;

pub use frames::Frames;
pub use frames::RenderExt;
pub use gpus::GpuInfo;
pub use gpus::gpus;
pub use revontulet_api::CacheMode;
pub use revontulet_api::ChromaLocation;
pub use revontulet_api::Chromaticity;
pub use revontulet_api::Clip;
pub use revontulet_api::ClipInfo;
pub use revontulet_api::ColourDescription;
pub use revontulet_api::ColourPrimaries;
pub use revontulet_api::ColourRange;
pub use revontulet_api::ContentLight;
pub use revontulet_api::Error;
pub use revontulet_api::FieldOrder;
pub use revontulet_api::Filter;
pub use revontulet_api::Frame;
pub use revontulet_api::FrameMut;
pub use revontulet_api::FrameProperties;
pub use revontulet_api::FrameShape;
pub use revontulet_api::GpuFilter;
pub use revontulet_api::GpuFrame;
pub use revontulet_api::GpuInputs;
pub use revontulet_api::GpuPass;
pub use revontulet_api::GpuPicture;
pub use revontulet_api::GpuShader;
pub use revontulet_api::GpuUse;
pub use revontulet_api::GpuWork;
pub use revontulet_api::HdrMetadata;
pub use revontulet_api::Inputs;
pub use revontulet_api::MasteringDisplay;
pub use revontulet_api::MatrixCoefficients;
pub use revontulet_api::PictureType;
pub use revontulet_api::PlaneLayout;
pub use revontulet_api::PlaneSize;
pub use revontulet_api::Plugin;
pub use revontulet_api::PluginStep;
pub use revontulet_api::Rational;
pub use revontulet_api::RenderContext;
pub use revontulet_api::RenderSettings;
pub use revontulet_api::Requests;
pub use revontulet_api::Result;
pub use revontulet_api::Sample;
pub use revontulet_api::SampleFormat;
pub use revontulet_api::Source;
pub use revontulet_api::SourceReader;
pub use revontulet_api::StepInput;
pub use revontulet_api::StepSetting;
pub use revontulet_api::StepValue;
pub use revontulet_api::StepValues;
pub use revontulet_api::TransferFunction;
pub use revontulet_filters::Blur;
pub use revontulet_filters::Borders;
pub use revontulet_filters::Condition;
pub use revontulet_filters::Conversion;
pub use revontulet_filters::Dither;
pub use revontulet_filters::FiltersExt;
pub use revontulet_filters::Formula;
pub use revontulet_filters::FramePick;
pub use revontulet_filters::MaskShape;
pub use revontulet_filters::PlaneFormulas;
pub use revontulet_filters::ResizeKernel;
pub use revontulet_filters::SampleRead;
pub use revontulet_filters::StackDirection;
pub use revontulet_filters::Turn;
pub use write_y4m::WriteY4mExt;

/// Video files as clips.
pub mod source {
    pub use revontulet_source::Decoder;
    pub use revontulet_source::FilmGrain;
    pub use revontulet_source::IndexCache;
    pub use revontulet_source::Indexing;
    pub use revontulet_source::Messages;
    pub use revontulet_source::SourceSettings;
    pub use revontulet_source::open;
    pub use revontulet_source::open_with;
}

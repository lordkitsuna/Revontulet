//! The public API of Revontulet: clips, frames, formats, errors and the
//! [`Filter`] trait.
//!
//! Plugins need nothing else, and scripts import `revontulet`, which has all of
//! this and more. A plugin implements [`Filter`] and never sees threads, caches or
//! the graph. A [`GpuFilter`] does the same work on a GPU. `docs/writing-a-plugin.md`
//! has an example of both.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod clip;
mod clip_info;
mod colour;
mod error;
mod filter;
mod format;
mod frame;
mod frame_properties;
mod gpu_filter;
mod gpu_shader;
mod gpu_work;
mod inputs;
#[doc(hidden)]
pub mod internals;
mod memory_use;
mod plugin;
mod plugin_step;
mod rational;
mod render_context;
mod render_settings;
mod requests;
mod sample;
mod source;
mod step_setting;
mod step_values;

pub use clip::Clip;
pub use clip_info::ClipInfo;
pub use colour::ChromaLocation;
pub use colour::ColourDescription;
pub use colour::ColourPrimaries;
pub use colour::ColourRange;
pub use colour::MatrixCoefficients;
pub use colour::TransferFunction;
pub use error::Error;
pub use error::Result;
pub use filter::Filter;
pub use format::FrameShape;
pub use format::PlaneLayout;
pub use format::PlaneSize;
pub use format::SampleFormat;
pub use frame::Frame;
pub use frame::FrameMut;
pub use frame_properties::Chromaticity;
pub use frame_properties::ContentLight;
pub use frame_properties::FieldOrder;
pub use frame_properties::FrameProperties;
pub use frame_properties::HdrMetadata;
pub use frame_properties::MasteringDisplay;
pub use frame_properties::PictureType;
pub use gpu_filter::GpuFilter;
pub use gpu_filter::GpuFrame;
pub use gpu_filter::GpuInputs;
pub use gpu_shader::GpuShader;
pub use gpu_work::GpuPass;
pub use gpu_work::GpuPicture;
pub use gpu_work::GpuWork;
pub use inputs::Inputs;
pub use plugin::Plugin;
pub use plugin_step::PluginStep;
pub use rational::Rational;
pub use render_context::RenderContext;
pub use render_settings::CacheMode;
pub use render_settings::GpuUse;
pub use render_settings::RenderSettings;
pub use requests::Requests;
pub use sample::Sample;
pub use source::Source;
pub use source::SourceReader;
pub use step_setting::StepInput;
pub use step_setting::StepSetting;
pub use step_values::StepValue;
pub use step_values::StepValues;

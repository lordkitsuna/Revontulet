//! Vulkan Video decoding: H.264, HEVC, AV1 and VP9.
//!
//! The stream types (`H264Stream` and its siblings) follow a video stream and
//! say which picture to decode where, and which one to show next. The decoder
//! types carry that out on a [`VideoDevice`].

pub mod av1;
mod codec_profile;
mod decode_error;
mod decoded_frame;
mod dpb_slot;
mod gpu_error;
pub mod h264;
mod hdr_metadata;
pub mod hevc;
mod nv12_frame;
mod p010_frame;
mod picture_id;
pub mod vp9;
#[allow(unsafe_code)]
mod vulkan;

pub use decode_error::DecodeError;
pub use decoded_frame::DecodedFrame;
pub use dpb_slot::DpbSlot;
pub use gpu_error::GpuError;
pub use hdr_metadata::Chromaticity;
pub use hdr_metadata::ContentLight;
pub use hdr_metadata::HdrMetadata;
pub use hdr_metadata::MasteringDisplay;
pub use nv12_frame::Nv12Frame;
pub use nv12_frame::VisibleRect;
pub use p010_frame::P010Frame;
pub use picture_id::PictureId;
pub use vulkan::Av1Decoder;
pub use vulkan::H264Decoder;
pub use vulkan::HevcDecoder;
pub use vulkan::VideoDevice;
pub use vulkan::Vp9Decoder;

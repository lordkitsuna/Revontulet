//! Work on the GPU: decoding video (H.264, HEVC, AV1 and VP9) and running
//! compute shaders.
//!
//! The stream types (`H264Stream` and its siblings) follow a video stream and
//! say which picture to decode where, and which one to show next. The decoder
//! types carry that out on a [`VideoDevice`]. [`FrameDecoder`] joins the two:
//! packets in, frames out. [`StreamFollower`] only reads what a video says about
//! itself, for decoders elsewhere, and needs no GPU.
//!
//! [`ComputeQueue`] runs shaders on the same device.

pub mod av1;
mod codec_profile;
mod decode_error;
mod decoded_frame;
mod dpb_slot;
mod frame_decoder;
mod gpu_error;
mod gpu_info;
pub mod h264;
mod hdr_metadata;
pub mod hevc;
mod nv12_frame;
mod p010_frame;
mod picture_id;
mod picture_info;
mod planar_memory;
mod sei_messages;
mod shader_code;
mod stream_follower;
mod video_error;
pub mod vp9;
#[allow(unsafe_code)]
mod vulkan;

pub use decode_error::DecodeError;
pub use decoded_frame::DecodedFrame;
pub use dpb_slot::DpbSlot;
pub use frame_decoder::Codec;
pub use frame_decoder::DecodedPicture;
pub use frame_decoder::FrameDecoder;
pub use frame_decoder::OutputFrame;
pub use gpu_error::GpuError;
pub use gpu_info::GpuInfo;
pub use hdr_metadata::Chromaticity;
pub use hdr_metadata::ContentLight;
pub use hdr_metadata::HdrMetadata;
pub use hdr_metadata::MasteringDisplay;
pub use nv12_frame::Nv12Frame;
pub use nv12_frame::VisibleRect;
pub use p010_frame::P010Frame;
pub use picture_id::PictureId;
pub use picture_info::FrameRate;
pub use picture_info::PictureInfo;
pub use picture_info::StreamColour;
pub use planar_memory::PictureDownload;
pub use planar_memory::PlanarMemory;
pub use planar_memory::PlaneBytes;
pub use shader_code::MAX_BINDINGS;
pub use stream_follower::MAX_PIXELS;
pub use stream_follower::StreamFollower;
pub use video_error::VideoError;
pub use vulkan::Av1Decoder;
pub use vulkan::ComputeQueue;
pub use vulkan::ComputeShader;
pub use vulkan::Download;
pub use vulkan::FrameView;
pub use vulkan::GpuCommand;
pub use vulkan::GpuMemory;
pub use vulkan::GpuPicture;
pub use vulkan::H264Decoder;
pub use vulkan::HevcDecoder;
pub use vulkan::MAX_GROUPS;
pub use vulkan::MemoryRange;
pub use vulkan::PendingFrame;
pub use vulkan::RANGE_ALIGNMENT;
pub use vulkan::ShaderRun;
pub use vulkan::Upload;
pub use vulkan::VideoDevice;
pub use vulkan::Vp9Decoder;

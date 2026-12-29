//! Tests of the stream types, which need no GPU, and of the decoders. The
//! latter are skipped on a machine without a Vulkan Video device, unless
//! `REVONTULET_REQUIRE_GPU` is set.

#![forbid(unsafe_code)]

mod av1_decode;
mod av1_stream;
mod common;
mod compute;
mod damaged_streams;
mod frame_decoder;
mod h264_decode;
mod h264_stream;
mod hevc_decode;
mod hevc_stream;
mod vp9_decode;
mod vp9_stream;

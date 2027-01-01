//! Known driver faults: codec profiles a driver offers but gets wrong. The
//! decoders decline them.

use vulkanalia::vk;

use crate::codec_profile::CodecProfile;
use crate::gpu_error::GpuError;
use crate::vulkan::video_device::VideoDevice;

/// Fails if the driver of `device` is known to decode `profile` wrong.
pub(crate) fn check(device: &VideoDevice, profile: CodecProfile) -> Result<(), GpuError> {
    match fault(device.driver_id(), profile) {
        Some(fault) => Err(GpuError::NotSupported(fault.to_owned())),
        None => Ok(()),
    }
}

/// Why `driver` cannot be trusted with `profile`, if it cannot.
fn fault(driver: vk::DriverId, profile: CodecProfile) -> Option<&'static str> {
    match (driver, profile) {
        // Mesa 26.3: every inter frame of 10-bit VP9 decodes wrong (about
        // 5 dB PSNR, FFmpeg's Vulkan decoder alike); key frames are right.
        (vk::DriverId::MESA_RADV, CodecProfile::Vp9Profile2) => {
            Some("RADV decodes 10-bit VP9 inter frames wrong")
        }
        // Mesa 26.3: now and then a decoder gets every inter frame wrong, in
        // one of 40 runs of FFmpeg's Vulkan decoder too. The others are right.
        (
            vk::DriverId::INTEL_OPEN_SOURCE_MESA,
            CodecProfile::Vp9Profile0 | CodecProfile::Vp9Profile2,
        ) => Some("Mesa's Intel driver sometimes decodes VP9 inter frames wrong"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_pairs_are_refused() {
        let radv = vk::DriverId::MESA_RADV;
        assert!(fault(radv, CodecProfile::Vp9Profile2).is_some(), "listed");
        assert_eq!(
            fault(radv, CodecProfile::Vp9Profile0),
            None,
            "other profile"
        );
        let anv = vk::DriverId::INTEL_OPEN_SOURCE_MESA;
        for profile in [CodecProfile::Vp9Profile0, CodecProfile::Vp9Profile2] {
            assert!(fault(anv, profile).is_some(), "{profile:?}");
        }
        assert_eq!(fault(anv, CodecProfile::H264), None, "other codec");
        let other = vk::DriverId::NVIDIA_PROPRIETARY;
        assert_eq!(
            fault(other, CodecProfile::Vp9Profile2),
            None,
            "other driver"
        );
    }
}

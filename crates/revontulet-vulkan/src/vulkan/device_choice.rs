//! `DeviceChoice`: the physical device the pipeline uses, and its video
//! queue families.

use std::ffi::c_void;

use vulkanalia::Instance;
use vulkanalia::Version;
use vulkanalia::vk;

use crate::gpu_error::GpuError;
use crate::vulkan::driver_switches;
use crate::vulkan::vulkan_instance::NEEDED_VERSION;

/// The environment variable that lets a device be used that is the processor in
/// disguise. Slow, but good for tests.
const ALLOW_SOFTWARE: &str = "REVONTULET_SOFTWARE_GPU";

/// A device for compute work, and for video if it can.
pub(crate) struct DeviceChoice {
    pub(crate) physical: vk::PhysicalDevice,
    pub(crate) device_name: String,
    pub(crate) driver: String,
    /// Which driver it is, for its known faults (`driver_quirks`).
    pub(crate) driver_id: vk::DriverId,
    /// The queue family that decodes video, or why there is none.
    pub(crate) decode_family: Result<u32, GpuError>,
    /// A family with graphics, compute and transfer: reading frames
    /// back.
    pub(crate) general_family: u32,
    /// The codec operations the decode family offers.
    pub(crate) operations: vk::VideoCodecOperationFlagsKHR,
    /// The device's extensions: only these may be enabled.
    pub(crate) extensions: Vec<vk::ExtensionName>,
    kind: vk::PhysicalDeviceType,
}

impl DeviceChoice {
    /// The best device of the system.
    pub(crate) fn choose(instance: &Instance) -> Result<Self, GpuError> {
        use vulkanalia::vk::InstanceV1_0;

        // SAFETY: `instance` is a live instance.
        let devices =
            unsafe { instance.enumerate_physical_devices() }.map_err(|code| GpuError::Vulkan {
                call: "vkEnumeratePhysicalDevices",
                code: code.to_string(),
            })?;
        let mut candidates = Vec::new();
        for physical in devices {
            candidates.extend(Self::inspect(instance, physical)?);
        }
        Self::best(candidates).ok_or(GpuError::NoDevice)
    }

    /// The device offering the most codec operations; on a tie a discrete GPU,
    /// a software one last, and the first otherwise. If none decodes video but a driver has it
    /// switched off, the reason is that one's, since the user can change it.
    fn best(candidates: Vec<Self>) -> Option<Self> {
        let switched_off = candidates
            .iter()
            .filter_map(|candidate| candidate.decode_family.as_ref().err())
            .find(|error| matches!(error, GpuError::VideoSwitchedOff { .. }))
            .cloned();
        let rank = |choice: &Self| {
            (
                choice.operations.bits().count_ones(),
                choice.kind == vk::PhysicalDeviceType::DISCRETE_GPU,
                choice.kind != vk::PhysicalDeviceType::CPU,
            )
        };
        let mut best = candidates.into_iter().rev().max_by_key(rank)?;
        if let (Err(reason), Some(switched_off)) = (&mut best.decode_family, switched_off) {
            *reason = switched_off;
        }
        Some(best)
    }

    /// `physical` as a candidate, if it has Vulkan 1.3 and a general queue.
    fn inspect(
        instance: &Instance,
        physical: vk::PhysicalDevice,
    ) -> Result<Option<Self>, GpuError> {
        use vulkanalia::vk::HasBuilder;
        use vulkanalia::vk::InstanceV1_0;
        use vulkanalia::vk::InstanceV1_1;

        let mut driver = vk::PhysicalDeviceDriverProperties::default();
        let mut properties = vk::PhysicalDeviceProperties2::builder().push_next(&mut driver);
        // SAFETY: `physical` belongs to `instance`; the chain lives for the
        // call.
        unsafe { instance.get_physical_device_properties2(physical, &mut properties) };
        let basic = properties.properties;
        let is_software = basic.device_type == vk::PhysicalDeviceType::CPU;
        if Version::from(basic.api_version) < NEEDED_VERSION
            || (is_software && std::env::var_os(ALLOW_SOFTWARE).is_none())
        {
            return Ok(None);
        }
        // A device without video whose driver keeps it switched off.
        let no_video = || match driver_switches::hidden_decoding(driver.driver_id) {
            Some(switch) => GpuError::VideoSwitchedOff {
                device: basic.device_name.to_string_lossy().into_owned(),
                switch,
            },
            None => GpuError::NoVideoDevice,
        };
        // SAFETY: `physical` belongs to `instance`.
        let extensions = unsafe { instance.enumerate_device_extension_properties(physical, None) }
            .map_err(|code| GpuError::Vulkan {
                call: "vkEnumerateDeviceExtensionProperties",
                code: code.to_string(),
            })?;
        let extensions: Vec<vk::ExtensionName> = extensions
            .iter()
            .map(|extension| extension.extension_name)
            .collect();
        let has_video = extensions.contains(&vk::KHR_VIDEO_QUEUE_EXTENSION.name);
        let families = queue_families(instance, physical, has_video);
        let decode = families
            .iter()
            .find(|family| has_video && family.flags.contains(vk::QueueFlags::VIDEO_DECODE_KHR));
        let general_flags =
            vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE | vk::QueueFlags::TRANSFER;
        let general = families
            .iter()
            .find(|family| family.flags.contains(general_flags));
        let Some(general) = general else {
            return Ok(None);
        };
        Ok(Some(Self {
            physical,
            device_name: basic.device_name.to_string_lossy().into_owned(),
            driver: format!(
                "{} {}",
                driver.driver_name.to_string_lossy(),
                driver.driver_info.to_string_lossy()
            ),
            driver_id: driver.driver_id,
            operations: decode.map_or(vk::VideoCodecOperationFlagsKHR::empty(), |family| {
                family.operations
            }),
            decode_family: decode.map(|family| family.index).ok_or_else(no_video),
            general_family: general.index,
            extensions,
            kind: basic.device_type,
        }))
    }
}

/// A queue family with the codec operations it offers.
struct QueueFamily {
    index: u32,
    flags: vk::QueueFlags,
    operations: vk::VideoCodecOperationFlagsKHR,
}

/// The queue families of `physical`, with their video properties if it has the
/// extension for them
/// (vulkanalia's wrapper of `vkGetPhysicalDeviceQueueFamilyProperties2`
/// takes no chain, so this calls the command itself).
fn queue_families(
    instance: &Instance,
    physical: vk::PhysicalDevice,
    has_video: bool,
) -> Vec<QueueFamily> {
    use vulkanalia::vk::InstanceV1_0;

    // SAFETY: `physical` belongs to `instance`.
    let count = unsafe { instance.get_physical_device_queue_family_properties(physical) }.len();
    let mut video = vec![vk::QueueFamilyVideoPropertiesKHR::default(); count];
    let mut families: Vec<vk::QueueFamilyProperties2> = Vec::with_capacity(count);
    for entry in &mut video {
        families.push(vk::QueueFamilyProperties2 {
            next: if has_video {
                std::ptr::from_mut(entry).cast::<c_void>()
            } else {
                std::ptr::null_mut()
            },
            ..Default::default()
        });
    }
    let mut written = u32::try_from(count).expect("a device has few queue families");
    // SAFETY: `families` holds `written` initialised structures, each
    // chained to its own element of `video`, which outlives the call and
    // is not moved; it is chained only if the device supports
    // VK_KHR_video_queue.
    unsafe {
        (instance
            .commands()
            .get_physical_device_queue_family_properties2)(
            physical,
            &mut written,
            families.as_mut_ptr(),
        );
    }
    let mut result = Vec::new();
    for (index, (family, video)) in families.iter().zip(&video).enumerate() {
        if index >= usize::try_from(written).unwrap_or(usize::MAX) {
            break;
        }
        result.push(QueueFamily {
            index: u32::try_from(index).expect("fewer families than u32::MAX"),
            flags: family.queue_family_properties.queue_flags,
            operations: video.video_codec_operations,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(kind: vk::PhysicalDeviceType, decode_family: Result<u32, GpuError>) -> DeviceChoice {
        DeviceChoice {
            physical: vk::PhysicalDevice::default(),
            device_name: String::new(),
            driver: String::new(),
            driver_id: vk::DriverId::MESA_RADV,
            operations: if decode_family.is_ok() {
                vk::VideoCodecOperationFlagsKHR::DECODE_H264
            } else {
                vk::VideoCodecOperationFlagsKHR::empty()
            },
            decode_family,
            general_family: 0,
            extensions: Vec::new(),
            kind,
        }
    }

    #[test]
    fn a_gpu_that_decodes_comes_first_and_software_last() {
        let (discrete, integrated, software) = (
            vk::PhysicalDeviceType::DISCRETE_GPU,
            vk::PhysicalDeviceType::INTEGRATED_GPU,
            vk::PhysicalDeviceType::CPU,
        );
        let no_video = || Err(GpuError::NoVideoDevice);
        for (candidates, expected) in [
            (
                vec![device(discrete, no_video()), device(integrated, Ok(1))],
                integrated,
            ),
            (
                vec![device(discrete, Ok(1)), device(integrated, Ok(1))],
                discrete,
            ),
            (
                vec![device(integrated, no_video()), device(software, no_video())],
                integrated,
            ),
            (
                vec![device(software, no_video()), device(integrated, no_video())],
                integrated,
            ),
        ] {
            let best = DeviceChoice::best(candidates).expect("there are devices");
            assert_eq!(best.kind, expected);
        }
        assert!(DeviceChoice::best(Vec::new()).is_none(), "there is none");
    }

    #[test]
    fn a_switch_on_any_device_is_named() {
        let switched_off = GpuError::VideoSwitchedOff {
            device: "one".to_owned(),
            switch: "a switch",
        };
        let candidates = vec![
            device(
                vk::PhysicalDeviceType::DISCRETE_GPU,
                Err(GpuError::NoVideoDevice),
            ),
            device(
                vk::PhysicalDeviceType::INTEGRATED_GPU,
                Err(switched_off.clone()),
            ),
        ];
        let best = DeviceChoice::best(candidates).expect("there are devices");
        assert_eq!(best.kind, vk::PhysicalDeviceType::DISCRETE_GPU);
        assert_eq!(best.decode_family, Err(switched_off));
    }
}

//! `DeviceChoice`: the physical device the pipeline uses, and its video
//! queue families.

use std::ffi::c_void;

use vulkanalia::Instance;
use vulkanalia::Version;
use vulkanalia::vk;

use crate::gpu_error::CHOSEN_DEVICE;
use crate::gpu_error::GpuError;
use crate::gpu_info::GpuInfo;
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

/// What the user asks for. Nothing if the variable is empty.
fn wanted() -> Option<String> {
    let wanted = std::env::var_os(CHOSEN_DEVICE)?;
    let wanted = wanted.to_string_lossy().trim().to_owned();
    (!wanted.is_empty()).then_some(wanted)
}

impl DeviceChoice {
    /// The device that the user asked for with [`CHOSEN_DEVICE`], or else the best of the system.
    pub(crate) fn choose(instance: &Instance) -> Result<Self, GpuError> {
        Self::wanted(Self::all(instance)?, wanted().as_deref())
    }

    /// All devices that could be used.
    pub(crate) fn list(instance: &Instance) -> Result<Vec<GpuInfo>, GpuError> {
        let all = Self::all(instance)?;
        let mut list: Vec<GpuInfo> = all.iter().map(Self::info).collect();
        let handles: Vec<_> = all.iter().map(|choice| choice.physical).collect();
        // Without one that fits, none is marked.
        if let Ok(chosen) = Self::wanted(all, wanted().as_deref()) {
            for (info, handle) in list.iter_mut().zip(handles) {
                info.is_chosen = handle == chosen.physical;
            }
        }
        Ok(list)
    }

    fn info(&self) -> GpuInfo {
        let mut codecs = Vec::new();
        for (operation, name) in [
            (vk::VideoCodecOperationFlagsKHR::DECODE_H264, "H.264"),
            (vk::VideoCodecOperationFlagsKHR::DECODE_H265, "HEVC"),
            (vk::VideoCodecOperationFlagsKHR::DECODE_AV1, "AV1"),
            (vk::VideoCodecOperationFlagsKHR::DECODE_VP9, "VP9"),
        ] {
            if self.operations.contains(operation) {
                codecs.push(name);
            }
        }
        GpuInfo {
            name: self.device_name.clone(),
            driver: self.driver.clone(),
            codecs,
            is_chosen: false,
        }
    }

    /// The best of those that fit `wanted`: a place in the list, counted from 1, or a part of the
    /// name. Numbers that are no place, such as 6800, are parts of a name.
    fn wanted(mut candidates: Vec<Self>, wanted: Option<&str>) -> Result<Self, GpuError> {
        if let Some(wanted) = wanted {
            let names = candidates.iter().map(|choice| choice.device_name.clone());
            let known: Vec<String> = names.collect();
            let place = wanted
                .parse()
                .ok()
                .and_then(|place: usize| place.checked_sub(1));
            if let Some(place) = place.filter(|&place| place < candidates.len()) {
                candidates = vec![candidates.swap_remove(place)];
            } else {
                let part = wanted.to_lowercase();
                candidates.retain(|choice| choice.device_name.to_lowercase().contains(&part));
            }
            // Without any GPU, that is the reason.
            if candidates.is_empty() && !known.is_empty() {
                return Err(GpuError::NoSuchDevice {
                    wanted: wanted.to_owned(),
                    known,
                });
            }
        }
        Self::best(candidates).ok_or(GpuError::NoDevice)
    }

    fn all(instance: &Instance) -> Result<Vec<Self>, GpuError> {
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
        Ok(candidates)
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

    fn named(names: &[&str]) -> Vec<DeviceChoice> {
        let names = names.iter().map(|name| {
            // The last ones are as good as the first.
            let mut choice = device(vk::PhysicalDeviceType::DISCRETE_GPU, Ok(1));
            choice.device_name = (*name).to_owned();
            choice
        });
        names.collect()
    }

    #[test]
    fn the_user_can_choose() {
        let names = [
            "AMD Radeon RX 6800 XT (RADV)",
            "Intel Arc A750",
            "Intel UHD 770",
        ];
        for (wanted, expected) in [
            (None, 0),
            (Some("arc"), 1),
            (Some("INTEL"), 1),
            (Some("uhd"), 2),
            (Some("1"), 0),
            (Some("3"), 2),
            (Some("6800"), 0),
            (Some("770"), 2),
        ] {
            let chosen = DeviceChoice::wanted(named(&names), wanted).expect("one fits");
            assert_eq!(chosen.device_name, names[expected], "{wanted:?}");
        }
    }

    #[test]
    fn a_gpu_that_is_not_there_is_an_error() {
        let found = DeviceChoice::wanted(named(&["One", "Two"]), Some("Arc")).err();
        let error = found.expect("none fits");
        assert_eq!(
            error.to_string(),
            "REVONTULET_GPU asks for `Arc`, but there is no such GPU. These are usable: 1. One, \
             2. Two"
        );
        let found = DeviceChoice::wanted(Vec::new(), Some("Arc")).err();
        assert_eq!(found, Some(GpuError::NoDevice), "there is none at all");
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

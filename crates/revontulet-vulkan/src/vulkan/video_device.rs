//! `VideoDevice`: a logical device with a general queue (graphics, compute,
//! transfer) and, if the GPU decodes video, a queue for that.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use vulkanalia::Device;
use vulkanalia::Instance;
use vulkanalia::vk;

use crate::gpu_error::GpuError;
use crate::gpu_info::GpuInfo;
use crate::vulkan::device_choice::DeviceChoice;
use crate::vulkan::vulkan_instance::VulkanInstance;

/// The device extensions the pipeline enables when the device has them
/// .
static WANTED_EXTENSIONS: [vk::Extension; 6] = [
    vk::KHR_VIDEO_QUEUE_EXTENSION,
    vk::KHR_VIDEO_DECODE_QUEUE_EXTENSION,
    vk::KHR_VIDEO_DECODE_H264_EXTENSION,
    vk::KHR_VIDEO_DECODE_H265_EXTENSION,
    vk::KHR_VIDEO_DECODE_AV1_EXTENSION,
    vk::KHR_VIDEO_DECODE_VP9_EXTENSION,
];

/// The device that [`VideoDevice::shared`] hands out while anyone uses it.
static SHARED: Mutex<Weak<VideoDevice>> = Mutex::new(Weak::new());

/// A logical device on the chosen GPU, made with one queue in a general family
/// and, if the GPU decodes video, one in the family for that.
pub struct VideoDevice {
    device: Device,
    name: String,
    driver: String,
    operations: vk::VideoCodecOperationFlagsKHR,
    driver_id: vk::DriverId,
    physical: vk::PhysicalDevice,
    memory: vk::PhysicalDeviceMemoryProperties,
    /// Why there is none, if the GPU decodes no video.
    decode_queue: Result<Queue, GpuError>,
    general_queue: Queue,
    /// The GPU was reset, so the device does nothing any more.
    is_lost: AtomicBool,
    /// Vulkan wants submissions to a queue, and waiting for the device, from
    /// one thread at a time. One lock serves both queues: they may be the same
    /// one, and submitting is quick.
    queues: Mutex<()>,
    /// Dropped after `device` (fields drop after `Drop::drop`).
    instance: VulkanInstance,
}

impl VideoDevice {
    /// The device that everything in the program shares, so that a decoded
    /// frame can be used without a copy to main memory. Opens it if nobody has
    /// it open, or if the GPU was reset.
    ///
    /// # Errors
    /// The same as for [`open`](Self::open).
    ///
    /// # Panics
    /// If opening a device panicked before, which is a bug.
    pub fn shared() -> Result<Arc<Self>, GpuError> {
        // Held while opening, so that threads that start together share one.
        let mut shared = SHARED.lock().expect("opening a device does not panic");
        if let Some(device) = shared.upgrade()
            && !device.is_lost()
        {
            return Ok(device);
        }
        let device = Arc::new(Self::open()?);
        *shared = Arc::downgrade(&device);
        Ok(device)
    }

    /// All GPUs that could be used.
    ///
    /// # Errors
    /// There is no Vulkan loader, or a Vulkan call fails.
    pub fn list() -> Result<Vec<GpuInfo>, GpuError> {
        DeviceChoice::list(VulkanInstance::new()?.instance())
    }

    /// Opens the GPU that the environment variable `REVONTULET_GPU` names: by a
    /// part of its name, or its place in [`list`](Self::list), counted from 1.
    /// Without it, opens the one that decodes the most codecs, which may be none.
    ///
    /// # Errors
    /// There is no Vulkan loader, no GPU with Vulkan 1.3, none that the variable
    /// names, or a Vulkan call fails.
    pub fn open() -> Result<Self, GpuError> {
        let instance = VulkanInstance::new()?;
        let choice = DeviceChoice::choose(instance.instance())?;
        use vulkanalia::vk::DeviceV1_0;
        use vulkanalia::vk::InstanceV1_0;

        let mut extensions = Vec::new();
        for extension in &WANTED_EXTENSIONS {
            if choice.extensions.contains(&extension.name) {
                extensions.push(extension.name);
            }
        }
        let device = create_device(&instance, &choice, &extensions)?;
        // SAFETY: `choice.physical` belongs to the instance.
        let memory = unsafe {
            instance
                .instance()
                .get_physical_device_memory_properties(choice.physical)
        };
        let queue = |family| Queue {
            family,
            // SAFETY: the device was made with one queue in each family that
            // `choice` names, and only those are passed.
            handle: unsafe { device.get_device_queue(family, 0) },
        };
        let decode_queue = choice.decode_family.map(queue);
        let general_queue = queue(choice.general_family);
        Ok(Self {
            device,
            name: choice.device_name,
            driver: choice.driver,
            operations: choice.operations,
            driver_id: choice.driver_id,
            physical: choice.physical,
            memory,
            decode_queue,
            general_queue,
            is_lost: AtomicBool::new(false),
            queues: Mutex::new(()),
            instance,
        })
    }

    /// Which driver runs the device.
    pub(crate) fn driver_id(&self) -> vk::DriverId {
        self.driver_id
    }

    pub(crate) fn device(&self) -> &Device {
        &self.device
    }

    pub(crate) fn instance(&self) -> &Instance {
        self.instance.instance()
    }

    pub(crate) fn physical(&self) -> vk::PhysicalDevice {
        self.physical
    }

    /// Waits until the device has nothing queued.
    pub(crate) fn wait_idle(&self) -> Result<(), GpuError> {
        use vulkanalia::vk::DeviceV1_0;

        let _queues = self.lock_queues();
        // SAFETY: no other thread uses a queue while `_queues` is held.
        unsafe { self.device.device_wait_idle() }
            .map_err(|code| GpuError::vulkan("vkDeviceWaitIdle", code))
    }

    /// Has to be held while a queue is used.
    pub(crate) fn lock_queues(&self) -> MutexGuard<'_, ()> {
        self.queues.lock().expect("no Vulkan call panics")
    }

    /// The error for a `call` that answered `code`. Remembers if the GPU was
    /// reset, so that the device is not handed out again.
    pub(crate) fn error(&self, call: &'static str, code: vk::ErrorCode) -> GpuError {
        if code == vk::ErrorCode::DEVICE_LOST {
            self.is_lost.store(true, Ordering::Relaxed);
        }
        GpuError::vulkan(call, code)
    }

    /// Fails unless the GPU decodes video of some kind.
    ///
    /// # Errors
    /// Why it does not.
    pub fn check_decodes_video(&self) -> Result<(), GpuError> {
        self.decode_queue().map(|_| ())
    }

    pub(crate) fn decode_queue(&self) -> Result<Queue, GpuError> {
        self.decode_queue.clone()
    }

    /// Whether the GPU was reset, so that the device does nothing any more.
    pub(crate) fn is_lost(&self) -> bool {
        self.is_lost.load(Ordering::Relaxed)
    }

    pub(crate) fn general_queue(&self) -> Queue {
        self.general_queue
    }

    /// A memory type allowed by `allowed` with all of `required`, one
    /// with `preferred` as well when there is one (drivers list slower
    /// types first: NVIDIA's first type is system memory).
    pub(crate) fn memory_type_preferring(
        &self,
        allowed: u32,
        required: vk::MemoryPropertyFlags,
        preferred: vk::MemoryPropertyFlags,
    ) -> Option<u32> {
        self.memory_type(allowed, required | preferred)
            .or_else(|| self.memory_type(allowed, required))
    }

    /// A memory type allowed by `allowed` (a `memory_type_bits` mask)
    /// with all of `wanted`.
    pub(crate) fn memory_type(&self, allowed: u32, wanted: vk::MemoryPropertyFlags) -> Option<u32> {
        let count = usize::try_from(self.memory.memory_type_count).unwrap_or(0);
        let types = &self.memory.memory_types[..count];
        for (index, memory_type) in types.iter().enumerate() {
            let index = u32::try_from(index).expect("at most 32 memory types");
            if allowed & (1 << index) != 0 && memory_type.property_flags.contains(wanted) {
                return Some(index);
            }
        }
        None
    }

    /// How many bytes the memory behind `memory_type` has in all.
    pub(crate) fn heap_size(&self, memory_type: u32) -> vk::DeviceSize {
        let memory_type = &self.memory.memory_types[memory_type as usize];
        self.memory.memory_heaps[memory_type.heap_index as usize].size
    }

    /// Fails unless the device decodes `operation`'s codec at all.
    pub(crate) fn check_codec(
        &self,
        operation: vk::VideoCodecOperationFlagsKHR,
    ) -> Result<(), GpuError> {
        self.check_decodes_video()?;
        if self.operations.contains(operation) {
            Ok(())
        } else {
            Err(GpuError::NotSupported("this codec".to_owned()))
        }
    }

    /// The GPU's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether this project's test clips have passed with the device's driver.
    #[must_use]
    pub fn is_tested(&self) -> bool {
        self.driver_id == vk::DriverId::MESA_RADV
    }

    /// The driver's name and version.
    #[must_use]
    pub fn driver(&self) -> &str {
        &self.driver
    }
}

impl Drop for VideoDevice {
    fn drop(&mut self) {
        use vulkanalia::vk::DeviceV1_0;

        // SAFETY: nothing made from the device outlives `self`; waiting
        // for idle first lets queued work finish before destruction.
        unsafe {
            // A failed wait (a lost device) changes nothing about what
            // has to be destroyed.
            let _ = self.device.device_wait_idle();
            self.device.destroy_device(None);
        }
    }
}

/// A queue and the family it belongs to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Queue {
    pub(crate) family: u32,
    pub(crate) handle: vk::Queue,
}

/// Whether the device offers `videoDecodeVP9`, which VP9 needs besides its
/// extension.
fn offers_vp9(instance: &VulkanInstance, choice: &DeviceChoice) -> bool {
    use vulkanalia::vk::HasBuilder;
    use vulkanalia::vk::InstanceV1_1;

    // The structure may only be chained when the device has the extension.
    if !choice
        .extensions
        .contains(&vk::KHR_VIDEO_DECODE_VP9_EXTENSION.name)
    {
        return false;
    }
    let mut vp9 = vk::PhysicalDeviceVideoDecodeVP9FeaturesKHR::default();
    let mut features = vk::PhysicalDeviceFeatures2::builder().push_next(&mut vp9);
    // SAFETY: `choice.physical` belongs to the instance; the chain holds
    // only a structure of an extension the device offers and lives for the
    // call.
    unsafe {
        instance
            .instance()
            .get_physical_device_features2(choice.physical, &mut features);
    }
    vp9.video_decode_vp9 == vk::TRUE
}

/// The device, with timeline semaphores and synchronization2.
fn create_device(
    instance: &VulkanInstance,
    choice: &DeviceChoice,
    extensions: &[vk::ExtensionName],
) -> Result<Device, GpuError> {
    use vulkanalia::vk::HasBuilder;

    let priorities = [1.0_f32];
    let mut queues = vec![
        vk::DeviceQueueCreateInfo::builder()
            .queue_family_index(choice.general_family)
            .queue_priorities(&priorities),
    ];
    // One queue per family.
    if let Ok(family) = choice.decode_family
        && family != choice.general_family
    {
        queues.push(
            vk::DeviceQueueCreateInfo::builder()
                .queue_family_index(family)
                .queue_priorities(&priorities),
        );
    }
    let mut names = Vec::with_capacity(extensions.len());
    for extension in extensions {
        names.push(extension.as_ptr());
    }
    let mut vulkan12 = vk::PhysicalDeviceVulkan12Features::builder().timeline_semaphore(true);
    let mut vulkan13 = vk::PhysicalDeviceVulkan13Features::builder().synchronization2(true);
    // VP9 needs its feature as well as its extension.
    let mut vp9 = vk::PhysicalDeviceVideoDecodeVP9FeaturesKHR::builder().video_decode_vp9(true);
    let mut info = vk::DeviceCreateInfo::builder()
        .queue_create_infos(&queues)
        .enabled_extension_names(&names)
        .push_next(&mut vulkan12)
        .push_next(&mut vulkan13);
    if offers_vp9(instance, choice) {
        info = info.push_next(&mut vp9);
    }
    // SAFETY: `choice.physical` belongs to the instance; the families
    // exist with at least one queue; every named extension is offered by
    // the device; the features are core in Vulkan 1.2 (required of a 1.3
    // device); `info` and everything it points to lives for the call.
    unsafe {
        instance
            .instance()
            .create_device(choice.physical, &info, None)
    }
    .map_err(|code| GpuError::Vulkan {
        call: "vkCreateDevice",
        code: code.to_string(),
    })
}

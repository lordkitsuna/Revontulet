//! `MappedMemory`: where the host sees a buffer's memory.

use std::ptr::NonNull;

/// The start of mapped, host-coherent memory. It only holds the address:
/// whoever reads or writes there has to rule out that anyone else does.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MappedMemory(NonNull<u8>);

// SAFETY: Vulkan memory stays mapped at one address for every thread, and the
// address alone gives no access.
unsafe impl Send for MappedMemory {}

// SAFETY: as for `Send`. Reading through `&MappedMemory` takes unsafe code,
// which has to rule out writes at the same time.
unsafe impl Sync for MappedMemory {}

impl MappedMemory {
    /// No memory yet. Nothing may be read there.
    pub(crate) const fn none() -> Self {
        Self(NonNull::dangling())
    }

    /// The address that `vkMapMemory` gave.
    pub(crate) fn new(address: *mut u8) -> Option<Self> {
        NonNull::new(address).map(Self)
    }

    pub(crate) fn address(self) -> *mut u8 {
        self.0.as_ptr()
    }
}

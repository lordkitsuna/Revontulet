//! `PlanarMemory`: a picture with one or more planes in the GPU's memory.

use std::sync::Arc;

use crate::gpu_error::GpuError;
use crate::vulkan::ComputeQueue;
use crate::vulkan::Download;
use crate::vulkan::GpuCommand;
use crate::vulkan::GpuMemory;
use crate::vulkan::MemoryRange;
use crate::vulkan::RANGE_ALIGNMENT;

/// Shaders read whole words, so rows take a multiple of this many bytes.
const ROW_ALIGNMENT: usize = 4;

/// The size of a plane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaneBytes {
    /// Bytes in a row.
    pub row: usize,
    /// Number of rows.
    pub height: usize,
}

/// A picture in the GPU's memory, as frames of filters are stored there: plane
/// after plane, each row padded to whole words.
pub struct PlanarMemory {
    // Shared by whoever copies to or from this memory later.
    queue: Arc<ComputeQueue>,
    memory: Arc<GpuMemory>,
    planes: Vec<Plane>,
    size: usize,
}

#[derive(Clone, Copy)]
struct Plane {
    bytes: PlaneBytes,
    offset: usize,
}

/// A picture on its way to main memory.
pub struct PictureDownload {
    download: Download,
    planes: Vec<Plane>,
}

impl PlaneBytes {
    /// Bytes from one row to the next.
    #[must_use]
    pub fn stride(&self) -> usize {
        self.row.next_multiple_of(ROW_ALIGNMENT)
    }

    fn size(&self) -> usize {
        self.stride() * self.height
    }
}

impl PlanarMemory {
    /// Memory with leftovers in it.
    ///
    /// # Errors
    /// The GPU has no memory left.
    pub fn allocate(queue: &Arc<ComputeQueue>, sizes: &[PlaneBytes]) -> Result<Self, GpuError> {
        let mut planes = Vec::with_capacity(sizes.len());
        let mut size = 0_usize;
        for &bytes in sizes {
            let offset = size.next_multiple_of(RANGE_ALIGNMENT);
            planes.push(Plane { bytes, offset });
            size = offset + bytes.size();
        }
        Ok(Self {
            queue: Arc::clone(queue),
            memory: Arc::new(queue.allocate(size)?),
            planes,
            size,
        })
    }

    /// The size of a plane.
    #[must_use]
    pub fn plane_bytes(&self, plane: usize) -> Option<PlaneBytes> {
        self.planes.get(plane).map(|plane| plane.bytes)
    }

    /// Where a plane is.
    #[must_use]
    pub fn plane(&self, plane: usize) -> Option<MemoryRange> {
        self.planes.get(plane).map(|plane| MemoryRange {
            memory: Arc::clone(&self.memory),
            offset: plane.offset,
            size: plane.bytes.size(),
        })
    }

    /// Bytes of all planes, padding included.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    /// The command that fills the memory. `fill` gets the number of each plane
    /// and its rows to write.
    ///
    /// # Errors
    /// There is no memory left, or `fill` fails.
    pub fn upload<E: From<GpuError>>(
        &self,
        mut fill: impl FnMut(usize, &mut dyn Iterator<Item = &mut [u8]>) -> Result<(), E>,
    ) -> Result<GpuCommand, E> {
        let mut from = self.queue.new_upload(self.size)?;
        let bytes = from.bytes_mut();
        for (number, plane) in self.planes.iter().enumerate() {
            let rows = &mut bytes[plane.offset..][..plane.bytes.size()];
            let mut rows = rows
                .chunks_exact_mut(plane.bytes.stride())
                .map(|row| &mut row[..plane.bytes.row]);
            fill(number, &mut rows)?;
        }
        Ok(GpuCommand::Upload {
            from,
            to: Arc::clone(&self.memory),
        })
    }

    /// Starts copying the picture to main memory, after all work submitted
    /// before.
    ///
    /// # Errors
    /// The GPU failed.
    pub fn download(&self) -> Result<PictureDownload, GpuError> {
        let everything = MemoryRange {
            memory: Arc::clone(&self.memory),
            offset: 0,
            size: self.size,
        };
        Ok(PictureDownload {
            download: self.queue.download(&everything)?,
            planes: self.planes.clone(),
        })
    }
}

impl PictureDownload {
    /// Waits for the picture and hands out the rows of each plane.
    ///
    /// # Errors
    /// The GPU was reset, or `read` fails.
    pub fn read<E: From<GpuError>>(
        &self,
        mut read: impl FnMut(usize, &mut dyn Iterator<Item = &[u8]>) -> Result<(), E>,
    ) -> Result<(), E> {
        let bytes = self.download.wait()?;
        for (number, plane) in self.planes.iter().enumerate() {
            let rows = &bytes[plane.offset..][..plane.bytes.size()];
            let mut rows = rows
                .chunks_exact(plane.bytes.stride())
                .map(|row| &row[..plane.bytes.row]);
            read(number, &mut rows)?;
        }
        Ok(())
    }
}

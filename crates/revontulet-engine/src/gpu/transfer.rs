//! Moves frames between main memory and the GPU's.

use std::sync::Arc;

use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::internals;
use revontulet_api::internals::GpuSamples;
use revontulet_api::internals::MemoryUse;
use revontulet_vulkan::GpuCommand;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::PictureDownload;
use revontulet_vulkan::PlanarMemory;

use crate::gpu::failure::failed;

/// Lets both kinds of errors out of the copying functions.
struct Failure(Error);

impl From<GpuError> for Failure {
    fn from(error: GpuError) -> Self {
        Self(failed(&error))
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self(error)
    }
}

/// The memory of a frame on the GPU.
pub(crate) fn planes(samples: &GpuSamples) -> Result<&PlanarMemory> {
    samples.memory::<PlanarMemory>().ok_or_else(|| Error::Gpu {
        reason: "a source made a frame that the engine does not know".to_owned(),
    })
}

/// The command that copies a frame in main memory to the GPU.
pub(crate) fn upload(frame: &Frame, to: &PlanarMemory) -> Result<GpuCommand> {
    to.upload::<Failure>(|plane, rows| {
        match frame.shape().sample {
            SampleFormat::U8 => {
                for (to, from) in rows.zip(frame.rows::<u8>(plane)?) {
                    to.copy_from_slice(from);
                }
            }
            SampleFormat::F32 => {
                for (to, from) in rows.zip(frame.rows::<f32>(plane)?) {
                    let (to, _) = to.as_chunks_mut::<4>();
                    for (to, from) in to.iter_mut().zip(from) {
                        *to = from.to_ne_bytes();
                    }
                }
            }
            _ => {
                for (to, from) in rows.zip(frame.rows::<u16>(plane)?) {
                    let (to, _) = to.as_chunks_mut::<2>();
                    for (to, from) in to.iter_mut().zip(from) {
                        *to = from.to_ne_bytes();
                    }
                }
            }
        }
        Ok(())
    })
    .map_err(|Failure(error)| error)
}

/// Makes sure that `frames` are in main memory, counted in `memory`. Waits for
/// the GPU if they are not.
pub(crate) fn to_main_memory<'frames>(
    frames: impl Iterator<Item = &'frames Frame>,
    memory: &Arc<MemoryUse>,
) -> Result<()> {
    let mut started = Vec::new();
    for frame in frames {
        if let Some(samples) = internals::gpu_samples(frame)
            && !internals::is_in_main_memory(frame)
        {
            let download = planes(samples)?
                .download()
                .map_err(|error| failed(&error))?;
            started.push((frame, download));
        }
    }
    for (frame, download) in started {
        let mut copy = internals::new_frame(frame.shape(), memory);
        read(&download, &mut copy).map_err(|Failure(error)| error)?;
        internals::add_main_samples(frame, copy);
    }
    Ok(())
}

fn read(download: &PictureDownload, to: &mut FrameMut) -> std::result::Result<(), Failure> {
    download.read(|plane, rows| {
        match to.shape().sample {
            SampleFormat::U8 => {
                for (to, from) in to.rows_mut::<u8>(plane)?.zip(rows) {
                    to.copy_from_slice(from);
                }
            }
            SampleFormat::F32 => {
                for (to, from) in to.rows_mut::<f32>(plane)?.zip(rows) {
                    let (from, _) = from.as_chunks::<4>();
                    for (to, from) in to.iter_mut().zip(from) {
                        *to = f32::from_ne_bytes(*from);
                    }
                }
            }
            _ => {
                for (to, from) in to.rows_mut::<u16>(plane)?.zip(rows) {
                    let (from, _) = from.as_chunks::<2>();
                    for (to, from) in to.iter_mut().zip(from) {
                        *to = u16::from_ne_bytes(*from);
                    }
                }
            }
        }
        Ok(())
    })
}

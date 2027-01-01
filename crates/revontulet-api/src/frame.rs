//! Frames: finished ones to read, and new ones to write.

use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::OnceLock;

use crate::Error;
use crate::FrameProperties;
use crate::FrameShape;
use crate::Result;
use crate::Sample;
use crate::memory_use::Allocation;
use crate::memory_use::MemoryUse;
use crate::sample::PlaneData;

/// A finished frame. It never changes, and cloning it is cheap.
#[derive(Clone, Debug)]
pub struct Frame {
    // Shared because the cache and several filters may hold one frame.
    content: Arc<Content>,
}

/// A new frame that a filter is still writing.
#[derive(Debug)]
pub struct FrameMut {
    shape: FrameShape,
    properties: FrameProperties,
    samples: Samples,
}

#[derive(Debug)]
struct Content {
    shape: FrameShape,
    properties: FrameProperties,
    // Shared because frames may differ in their properties alone.
    samples: Arc<Places>,
}

/// Where the samples of a finished frame are: in main memory, on the GPU or
/// both. The engine adds the place that is missing before anyone needs it.
#[derive(Debug)]
struct Places {
    /// Shared with the same frame without its samples on the GPU.
    main: OnceLock<Arc<Samples>>,
    gpu: OnceLock<GpuSamples>,
}

/// The samples of a frame on the GPU.
#[derive(Debug)]
pub struct GpuSamples {
    /// Only the engine and the sources know the type.
    ///
    /// Nothing changes it after it is shared, so a panic leaves no half-done
    /// state behind.
    memory: AssertUnwindSafe<Arc<dyn Any + Send + Sync>>,
    /// Counts them.
    #[expect(dead_code, reason = "held for its Drop")]
    allocation: Allocation,
}

#[derive(Clone, Debug)]
struct Samples {
    planes: Vec<Plane>,
    /// Counts the planes. Last, so that they are freed first.
    #[expect(dead_code, reason = "held for its Drop")]
    allocation: Allocation,
}

#[derive(Clone, Debug)]
struct Plane {
    /// Samples in a row, never zero.
    width: usize,
    data: PlaneData,
}

impl Frame {
    /// The format and size.
    #[must_use]
    pub fn shape(&self) -> FrameShape {
        self.content.shape
    }

    /// The rows of one plane, from top to bottom.
    ///
    /// # Errors
    /// If there is no such plane, or its samples are not stored as `T`.
    /// [`Error::OnGpu`] in the one case described there.
    pub fn rows<T: Sample>(&self, plane: usize) -> Result<impl Iterator<Item = &[T]>> {
        let content = &*self.content;
        let samples = content.samples.main.get().ok_or(Error::OnGpu)?;
        let found = samples
            .planes
            .get(plane)
            .ok_or_else(|| samples.no_such_plane(plane))?;
        let samples = T::slice(&found.data).ok_or_else(|| wrong_sample_type::<T>(content.shape))?;
        Ok(samples.chunks_exact(found.width))
    }

    /// What is known about the frame besides its samples.
    #[must_use]
    pub fn properties(&self) -> &FrameProperties {
        &self.content.properties
    }

    /// A writable copy. Always copies every sample.
    ///
    /// # Errors
    /// [`Error::OnGpu`] in the one case described there.
    pub fn to_mut(&self) -> Result<FrameMut> {
        let samples = self.content.samples.main.get().ok_or(Error::OnGpu)?;
        Ok(FrameMut {
            shape: self.content.shape,
            properties: self.content.properties.clone(),
            samples: samples.as_ref().clone(),
        })
    }

    /// The same picture with other properties. The samples are shared, not
    /// copied.
    #[must_use]
    pub fn with_properties(&self, properties: FrameProperties) -> Frame {
        Self {
            content: Arc::new(Content {
                shape: self.content.shape,
                properties,
                samples: Arc::clone(&self.content.samples),
            }),
        }
    }

    /// A frame whose samples are only on the GPU.
    pub(crate) fn on_gpu(
        shape: FrameShape,
        properties: FrameProperties,
        samples: GpuSamples,
    ) -> Self {
        Self::new(
            shape,
            properties,
            Places {
                main: OnceLock::new(),
                gpu: OnceLock::from(samples),
            },
        )
    }

    pub(crate) fn gpu_samples(&self) -> Option<&GpuSamples> {
        self.content.samples.gpu.get()
    }

    pub(crate) fn add_gpu_samples(&self, samples: GpuSamples) {
        // If two threads made one at the same time, either is good.
        let _ = self.content.samples.gpu.set(samples);
    }

    pub(crate) fn is_in_main_memory(&self) -> bool {
        self.content.samples.main.get().is_some()
    }

    pub(crate) fn add_main_samples(&self, copy: FrameMut) {
        // The same.
        let _ = self.content.samples.main.set(Arc::new(copy.samples));
    }

    /// The same frame without its samples on the GPU.
    pub(crate) fn in_main_memory_only(&self) -> Self {
        let main = self.content.samples.main.clone();
        self.with_places(Places {
            main,
            gpu: OnceLock::new(),
        })
    }

    /// The same frame without any samples.
    pub(crate) fn without_samples(&self) -> Self {
        self.with_places(Places {
            main: OnceLock::new(),
            gpu: OnceLock::new(),
        })
    }

    fn with_places(&self, places: Places) -> Self {
        Self::new(self.shape(), self.properties().clone(), places)
    }

    fn new(shape: FrameShape, properties: FrameProperties, places: Places) -> Self {
        Self {
            content: Arc::new(Content {
                shape,
                properties,
                samples: Arc::new(places),
            }),
        }
    }
}

impl FrameMut {
    /// A frame of zeros. `shape` must come from a validated `ClipInfo`.
    pub(crate) fn new(
        shape: FrameShape,
        properties: FrameProperties,
        memory: &Arc<MemoryUse>,
    ) -> Self {
        let bytes = shape.byte_count().expect("a valid clip's frames fit");
        let allocation = Allocation::new(memory, bytes);
        let mut planes = Vec::with_capacity(shape.layout.plane_count());
        for plane in 0..shape.layout.plane_count() {
            let size = shape
                .plane_size(plane)
                .expect("every plane below plane_count has a size");
            planes.push(Plane {
                width: size.width,
                data: PlaneData::zeroed(shape.sample, size.width * size.height),
            });
        }
        Self {
            shape,
            properties,
            samples: Samples { planes, allocation },
        }
    }

    /// The format and size.
    #[must_use]
    pub fn shape(&self) -> FrameShape {
        self.shape
    }

    /// The writable rows of one plane, from top to bottom.
    ///
    /// # Errors
    /// If there is no such plane, or its samples are not stored as `T`.
    pub fn rows_mut<T: Sample>(&mut self, plane: usize) -> Result<impl Iterator<Item = &mut [T]>> {
        let missing = self.samples.no_such_plane(plane);
        let shape = self.shape;
        let found = self.samples.planes.get_mut(plane).ok_or(missing)?;
        let samples = T::slice_mut(&mut found.data).ok_or_else(|| wrong_sample_type::<T>(shape))?;
        Ok(samples.chunks_exact_mut(found.width))
    }

    /// What is known about the frame besides its samples, to change.
    pub fn properties_mut(&mut self) -> &mut FrameProperties {
        &mut self.properties
    }

    /// Ends writing.
    #[must_use]
    pub fn finish(self) -> Frame {
        Frame::new(
            self.shape,
            self.properties,
            Places {
                main: OnceLock::from(Arc::new(self.samples)),
                gpu: OnceLock::new(),
            },
        )
    }
}

impl GpuSamples {
    /// `memory` holds the samples, which take `bytes`, counted in `counter`.
    #[must_use]
    pub fn new(memory: Arc<dyn Any + Send + Sync>, bytes: usize, counter: &Arc<MemoryUse>) -> Self {
        Self {
            memory: AssertUnwindSafe(memory),
            allocation: Allocation::new(counter, bytes),
        }
    }

    /// What was given to [`new`](Self::new), if it is a `T`.
    #[must_use]
    pub fn memory<T: Any>(&self) -> Option<&T> {
        self.memory.downcast_ref::<T>()
    }
}

impl Samples {
    fn no_such_plane(&self, plane: usize) -> Error {
        Error::NoSuchPlane {
            plane,
            plane_count: self.planes.len(),
        }
    }
}

fn wrong_sample_type<T: Sample>(shape: FrameShape) -> Error {
    Error::WrongSampleType {
        requested: T::NAME,
        found: shape.sample,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PlaneLayout;
    use crate::Rational;
    use crate::SampleFormat;

    fn blank(sample: SampleFormat) -> FrameMut {
        let shape = FrameShape::new(sample, PlaneLayout::Yuv420, 5, 3);
        FrameMut::new(
            shape,
            FrameProperties::default(),
            &Arc::new(MemoryUse::default()),
        )
    }

    #[test]
    fn rows_have_the_size_of_their_plane() {
        let frame = blank(SampleFormat::U10).finish();
        for (plane, width, height) in [(0, 5, 3), (1, 3, 2), (2, 3, 2)] {
            let rows: Vec<&[u16]> = frame.rows(plane).expect("a u16 plane").collect();
            assert_eq!(rows.len(), height, "rows of plane {plane}");
            assert!(
                rows.iter().all(|row| row.len() == width),
                "every row of plane {plane} has {width} samples"
            );
        }
    }

    #[test]
    fn a_frame_without_samples_in_main_memory_has_no_copy() {
        let frame = blank(SampleFormat::U8).finish();
        assert!(frame.to_mut().is_ok(), "its samples are there");
        let copy = frame.without_samples().to_mut();
        assert!(matches!(copy.err(), Some(Error::OnGpu)), "nothing to copy");
    }

    #[test]
    fn the_wrong_type_or_plane_is_an_error() {
        let mut frame = blank(SampleFormat::U8);
        assert!(
            matches!(
                frame.rows_mut::<f32>(0).err(),
                Some(Error::WrongSampleType {
                    requested: "f32",
                    found: SampleFormat::U8
                })
            ),
            "8-bit samples must not be written as f32"
        );
        let frame = frame.finish();
        assert!(
            matches!(
                frame.rows::<u16>(0).err(),
                Some(Error::WrongSampleType {
                    requested: "u16",
                    found: SampleFormat::U8
                })
            ),
            "8-bit samples must not be read as u16"
        );
        assert!(
            matches!(
                frame.rows::<u8>(3).err(),
                Some(Error::NoSuchPlane {
                    plane: 3,
                    plane_count: 3
                })
            ),
            "there are only planes 0 to 2"
        );
    }

    #[test]
    fn frames_are_counted_until_the_last_owner_drops_them() {
        let memory = Arc::new(MemoryUse::default());
        let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 4, 4);
        let frame = FrameMut::new(shape, FrameProperties::default(), &memory).finish();
        let shared = frame.clone();
        assert_eq!(memory.live(), 32, "a shared frame counts once");
        let copy = frame.to_mut().expect("samples in main memory");
        assert_eq!(memory.live(), 64, "a copy takes its own memory");
        drop((frame, copy));
        assert_eq!(memory.live(), 32, "one owner is left");
        drop(shared);
        assert_eq!((memory.live(), memory.peak()), (0, 64), "all are gone");
    }

    #[test]
    fn other_properties_share_the_samples() {
        let memory = Arc::new(MemoryUse::default());
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 4, 4);
        let frame = FrameMut::new(shape, FrameProperties::default(), &memory).finish();
        let properties = FrameProperties {
            timestamp: Some(Rational::new(1, 25)),
            ..FrameProperties::default()
        };
        let changed = frame.with_properties(properties.clone());
        assert_eq!(changed.properties(), &properties);
        assert_eq!(frame.properties(), &FrameProperties::default());
        assert_eq!(memory.live(), 16, "the samples are not copied");
        drop(frame);
        assert_eq!(memory.live(), 16, "the changed frame still holds them");
        drop(changed);
        assert_eq!(memory.live(), 0, "all are gone");
    }

    #[test]
    fn writing_to_a_copy_leaves_the_original_alone() {
        let original = blank(SampleFormat::F32).finish();
        let mut copy = original.to_mut().expect("samples in main memory");
        for row in copy.rows_mut::<f32>(0).expect("an f32 plane") {
            row.fill(1.0);
        }
        let first = |frame: &Frame| {
            let mut rows = frame.rows::<f32>(0).expect("an f32 plane");
            rows.next().expect("at least one row").to_vec()
        };
        assert_eq!(first(&copy.finish()), [1.0; 5]);
        assert_eq!(first(&original), [0.0; 5]);
    }
}

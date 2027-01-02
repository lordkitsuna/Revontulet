//! `Picture`: a grid of samples in the GPU's memory.

use std::sync::Arc;

use revontulet_api::FrameShape;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::internals::ScratchShape;
use revontulet_vulkan::MemoryRange;
use revontulet_vulkan::PlanarMemory;
use revontulet_vulkan::PlaneBytes;

use crate::gpu::failure::wrong;

/// Workgroups are this many invocations wide and high.
pub(crate) const GROUP: [usize; 2] = [8, 8];

/// The same for shaders that make blocks. All of a group are in one row, so what they read by the
/// row alone is the same for all. GPUs then read it once for many invocations.
pub(crate) const BLOCK_GROUP: [usize; 2] = [32, 1];

const VECTOR_BYTES: usize = 16;

/// How shaders find samples in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SampleKind {
    /// Four to a word.
    Byte,
    /// Two to a word, up to the given value.
    Short {
        max: u16,
    },
    Float,
    /// Four floats.
    Vector,
}

/// A grid of samples in the GPU's memory.
#[derive(Clone)]
pub(crate) struct Picture {
    pub(crate) range: MemoryRange,
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// From one row to the next: vectors for [`SampleKind::Vector`], words for
    /// all others.
    pub(crate) stride: usize,
}

impl SampleKind {
    pub(crate) fn of(sample: SampleFormat) -> Self {
        match (sample.bytes_per_sample(), sample.max_value()) {
            (1, _) => Self::Byte,
            (_, Some(max)) => Self::Short { max },
            (_, None) => Self::Float,
        }
    }

    /// Of a picture for use between passes.
    pub(crate) fn of_scratch(shape: &ScratchShape) -> Self {
        if shape.is_vector {
            Self::Vector
        } else {
            Self::Float
        }
    }

    /// The same for all kinds that are read alike.
    pub(crate) fn as_read(self) -> Self {
        match self {
            Self::Short { .. } => Self::Short { max: u16::MAX },
            other => other,
        }
    }

    /// How many samples one invocation of a shader makes.
    pub(crate) fn per_invocation(self) -> usize {
        match self {
            Self::Byte => 4,
            Self::Short { .. } => 2,
            Self::Float | Self::Vector => 1,
        }
    }
}

impl Picture {
    /// One plane of a frame.
    pub(crate) fn of_plane(shape: FrameShape, memory: &PlanarMemory, plane: usize) -> Result<Self> {
        let (Some(size), Some(range), Some(bytes)) = (
            shape.plane_size(plane),
            memory.plane(plane),
            memory.plane_bytes(plane),
        ) else {
            return Err(wrong(format!("there is no plane {plane}")));
        };
        Ok(Self {
            range,
            width: size.width,
            height: size.height,
            stride: bytes.stride() / 4,
        })
    }

    /// How many bytes a picture for use between passes takes.
    pub(crate) fn scratch_size(shape: &ScratchShape) -> Result<usize> {
        let &ScratchShape {
            width,
            height,
            is_vector,
        } = shape;
        let sample_bytes = if is_vector { VECTOR_BYTES } else { 4 };
        width
            .checked_mul(height)
            .and_then(|samples| samples.checked_mul(sample_bytes))
            .filter(|&size| size > 0)
            .ok_or_else(|| wrong(format!("a scratch picture cannot be {width}x{height}")))
    }

    /// A picture for use between passes. `range` has [`scratch_size`](Self::scratch_size) bytes.
    pub(crate) fn scratch(shape: &ScratchShape, range: MemoryRange) -> Self {
        Self {
            range,
            width: shape.width,
            height: shape.height,
            stride: shape.width,
        }
    }

    pub(crate) fn is_same_place(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.range.memory, &other.range.memory)
            && self.range.offset == other.range.offset
    }

    /// How many workgroups make `rows` rows of the picture. Each makes `group_samples` columns and
    /// rows.
    pub(crate) fn groups(&self, rows: usize, group_samples: [usize; 2]) -> Result<[u32; 2]> {
        let count = |samples: usize, side: usize| {
            u32::try_from(samples.div_ceil(side)).map_err(|_| wrong("a picture is too large"))
        };
        let [across, down] = group_samples;
        Ok([count(self.stride, across)?, count(rows, down)?])
    }
}

/// The sizes of all planes of a frame, whose shape is valid.
pub(crate) fn plane_bytes(shape: FrameShape) -> Vec<PlaneBytes> {
    let sample_bytes = shape.sample.bytes_per_sample();
    (0..shape.layout.plane_count())
        .filter_map(|plane| shape.plane_size(plane))
        .map(|size| PlaneBytes {
            row: size.width * sample_bytes,
            height: size.height,
        })
        .collect()
}

//! `GpuFrames`: makes frames from decoded pictures without leaving the GPU.

use std::sync::Arc;

use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::internals;
use revontulet_api::internals::GpuSamples;
use revontulet_api::internals::MemoryUse;
use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::ComputeShader;
use revontulet_vulkan::GpuCommand;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::GpuPicture;
use revontulet_vulkan::PlanarMemory;
use revontulet_vulkan::PlaneBytes;
use revontulet_vulkan::ShaderRun;
use revontulet_vulkan::VisibleRect;

use super::vulkan_source::P010_SHIFT;

/// Takes the visible part of one plane out of a picture, and out of the pairs
/// that Cb and Cr come in. After constants for the size of the samples.
const SHADER: &str = "
@group(0) @binding(0) var<storage, read_write> plane: array<u32>;
@group(0) @binding(1) var<storage, read> picture: array<u32>;
@group(0) @binding(2) var<storage, read> parameters: array<u32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let width = parameters[0];
    let height = parameters[1];
    // In words.
    let stride = parameters[2];
    // The place of the first sample, and how far it is to the one below and to
    // the next.
    let start = parameters[3];
    let down = parameters[4];
    let step = parameters[5];
    if id.x >= stride || id.y >= height {
        return;
    }
    var word = 0u;
    for (var number = 0u; number < PER_WORD; number++) {
        let x = id.x * PER_WORD + number;
        if x < width {
            let place = start + id.y * down + x * step;
            let sample = (picture[place / PER_WORD] >> (place % PER_WORD * BITS)) & MASK;
            word |= (sample >> UNUSED) << (number * BITS);
        }
    }
    plane[id.y * stride + id.x] = word;
}
";

/// How many invocations of the shader run in a group, in each direction.
const GROUP_SIDE: usize = 8;

/// Makes frames from decoded pictures without leaving the GPU.
pub(crate) struct GpuFrames {
    queue: Arc<ComputeQueue>,
    /// Shared with the commands that run it.
    shader: Arc<ComputeShader>,
    sample_bytes: usize,
}

impl GpuFrames {
    /// For pictures whose samples take `sample_bytes`, 1 or 2.
    pub(crate) fn new(sample_bytes: usize) -> Result<Self, GpuError> {
        let bits = sample_bytes * 8;
        let unused = if sample_bytes == 1 { 0 } else { P010_SHIFT };
        let text = format!(
            "const BITS = {bits}u;
const PER_WORD = {}u;
const MASK = {}u;
const UNUSED = {unused}u;
{SHADER}",
            32 / bits,
            (1_u32 << bits) - 1,
        );
        let queue = ComputeQueue::shared()?;
        Ok(Self {
            shader: Arc::new(ComputeShader::compile(queue.device(), &text)?),
            queue,
            sample_bytes,
        })
    }

    /// What the decoder takes memory from.
    pub(crate) fn queue(&self) -> &Arc<ComputeQueue> {
        &self.queue
    }

    /// Starts making a 4:2:0 frame of `shape` from the visible part of
    /// `picture`. `memory` counts it.
    pub(crate) fn frame(
        &self,
        picture: &GpuPicture,
        visible: VisibleRect,
        shape: FrameShape,
        properties: FrameProperties,
        memory: &Arc<MemoryUse>,
    ) -> Result<Frame, GpuError> {
        let count = shape.layout.plane_count();
        let sizes = (0..count).filter_map(|plane| shape.plane_size(plane));
        let sizes: Vec<PlaneBytes> = sizes
            .map(|size| PlaneBytes {
                row: size.width * self.sample_bytes,
                height: size.height,
            })
            .collect();
        let planes = PlanarMemory::allocate(&self.queue, &sizes)?;
        let mut commands = Vec::with_capacity(count);
        for (plane, &size) in sizes.iter().enumerate() {
            commands.push(self.command(picture, visible, &planes, plane, size)?);
        }
        self.queue.submit(commands)?;
        let size = planes.size();
        let samples = GpuSamples::new(Arc::new(planes), size, memory);
        Ok(internals::new_gpu_frame(shape, properties, samples))
    }

    fn command(
        &self,
        picture: &GpuPicture,
        visible: VisibleRect,
        planes: &PlanarMemory,
        plane: usize,
        size: PlaneBytes,
    ) -> Result<GpuCommand, GpuError> {
        let count = |value: u32| usize::try_from(value).expect("at least 32 bits");
        let (left, top) = (count(visible.left), count(visible.top));
        // Rows of pairs are as long as rows of luma.
        let (from, start, step) = match plane {
            0 => (&picture.luma, top * picture.width + left, 1),
            _ => {
                let start = top / 2 * picture.width + left + (plane - 1);
                (&picture.chroma, start, 2)
            }
        };
        let stride = size.stride() / 4;
        let mut parameters = Vec::with_capacity(6);
        for value in [
            size.row / self.sample_bytes,
            size.height,
            stride,
            start,
            picture.width,
            step,
        ] {
            parameters.push(word(value)?);
        }
        let target = planes.plane(plane).expect("it has all planes of the shape");
        Ok(GpuCommand::Run(ShaderRun {
            shader: Arc::clone(&self.shader),
            memory: vec![target, from.clone()],
            parameters,
            groups: [
                word(stride.div_ceil(GROUP_SIDE))?,
                word(size.height.div_ceil(GROUP_SIDE))?,
            ],
            work: size.row / self.sample_bytes * size.height,
        }))
    }
}

fn word(value: usize) -> Result<u32, GpuError> {
    u32::try_from(value).map_err(|_| GpuError::NotSupported("so large a picture".to_owned()))
}

#[cfg(test)]
mod tests {
    use revontulet_api::PlaneLayout;
    use revontulet_api::SampleFormat;
    use revontulet_vulkan::MemoryRange;
    use revontulet_vulkan::VideoDevice;

    use super::*;

    const WIDTH: usize = 38;
    const HEIGHT: usize = 20;

    /// The sample at `index` of a picture, in 8 bits or 10.
    fn sample(plane: usize, index: usize, sample_bytes: usize) -> usize {
        (index * 7 + plane * 100) % (1 << if sample_bytes == 1 { 8 } else { 10 })
    }

    fn has_gpu() -> bool {
        match VideoDevice::shared() {
            Ok(_) => true,
            Err(error) => {
                assert!(
                    std::env::var_os("REVONTULET_REQUIRE_GPU").is_none(),
                    "REVONTULET_REQUIRE_GPU is set, but: {error}"
                );
                eprintln!("skipped: {error}");
                false
            }
        }
    }

    /// A picture as decoders leave it.
    fn picture(queue: &Arc<ComputeQueue>, sample_bytes: usize) -> GpuPicture {
        let row = WIDTH * sample_bytes;
        let mut ranges = Vec::new();
        for (plane, height) in [HEIGHT, HEIGHT / 2].into_iter().enumerate() {
            let mut upload = queue
                .new_upload((row * height).next_multiple_of(4))
                .expect("a few bytes");
            let size = upload.bytes_mut().len();
            for (index, to) in upload
                .bytes_mut()
                .chunks_exact_mut(sample_bytes)
                .enumerate()
            {
                let sample = sample(plane, index, sample_bytes);
                let sample = if sample_bytes == 1 {
                    sample
                } else {
                    sample << 6
                };
                to.copy_from_slice(&sample.to_le_bytes()[..sample_bytes]);
            }
            let memory = Arc::new(queue.allocate(size).expect("a few bytes"));
            let command = GpuCommand::Upload {
                from: upload,
                to: Arc::clone(&memory),
            };
            queue.submit(vec![command]).expect("it fits");
            ranges.push(MemoryRange {
                memory,
                offset: 0,
                size,
            });
        }
        let chroma = ranges.pop().expect("two planes");
        GpuPicture {
            width: WIDTH,
            height: HEIGHT,
            sample_bytes,
            luma: ranges.pop().expect("two planes"),
            chroma,
        }
    }

    #[test]
    fn frames_hold_the_visible_part_of_each_channel() {
        if !has_gpu() {
            return;
        }
        let visible = VisibleRect {
            left: 2,
            top: 6,
            width: 34,
            height: 14,
        };
        for (sample_bytes, format) in [(1, SampleFormat::U8), (2, SampleFormat::U10)] {
            let frames = GpuFrames::new(sample_bytes).expect("the shader is sound");
            let picture = picture(frames.queue(), sample_bytes);
            let shape = FrameShape::new(format, PlaneLayout::Yuv420, 34, 14);
            let memory = Arc::default();
            let frame = frames
                .frame(
                    &picture,
                    visible,
                    shape,
                    FrameProperties::default(),
                    &memory,
                )
                .expect("the work is sound");
            assert!(memory.live() > 0, "it is counted");
            let planes = internals::gpu_samples(&frame)
                .and_then(GpuSamples::memory::<PlanarMemory>)
                .expect("it is on the GPU");
            let download = planes.download().expect("the copy starts");
            let mut rows_seen = 0;
            let result: Result<(), GpuError> = download.read(|plane, rows| {
                for (y, row) in rows.enumerate() {
                    for (x, bytes) in row.chunks_exact(sample_bytes).enumerate() {
                        let expected = match plane {
                            0 => sample(0, (y + 6) * WIDTH + x + 2, sample_bytes),
                            _ => sample(1, (y + 3) * WIDTH + x * 2 + 1 + plane, sample_bytes),
                        };
                        let mut found = [0; 8];
                        found[..sample_bytes].copy_from_slice(bytes);
                        assert_eq!(
                            usize::from_le_bytes(found),
                            expected,
                            "{format:?}, plane {plane}, {x}x{y}"
                        );
                    }
                    rows_seen += 1;
                }
                Ok(())
            });
            result.expect("the copy ends");
            assert_eq!(rows_seen, 14 + 7 + 7);
        }
    }
}

//! A video file decoded on the GPU.

use std::sync::Arc;

use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::SampleFormat;
use revontulet_api::Source;
use revontulet_api::SourceReader;
use revontulet_api::internals;
use revontulet_api::internals::MemoryUse;
use revontulet_vulkan::Codec;
use revontulet_vulkan::DecodedPicture;
use revontulet_vulkan::FrameDecoder;
use revontulet_vulkan::FrameView;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::GpuPicture;
use revontulet_vulkan::PendingFrame;
use revontulet_vulkan::PictureInfo;
use revontulet_vulkan::VideoDevice;
use revontulet_vulkan::VisibleRect;

use super::gpu_frames::GpuFrames;
use super::running::ReadError;
use super::running::Running;
use crate::FilmGrain;
use crate::Messages;
use crate::SourceSettings;
use crate::message;
use crate::stream_description;
use crate::video_packets::OwnVideo;
use crate::video_packets::VideoPackets;

const DECODER: &str = "Vulkan";

/// 10-bit samples are stored in the upper bits of 16.
pub(crate) const P010_SHIFT: u32 = 6;

/// A video file decoded on the GPU.
#[derive(Clone, Debug)]
pub(crate) struct VulkanSource {
    // Shared with the readers, which outlive a call to `open`.
    video: Arc<Video>,
    device: String,
}

/// What stays the same while a video is read.
#[derive(Debug)]
pub(crate) struct Video {
    pub(crate) source: Arc<VideoPackets>,
    messages: Messages,
    pub(crate) film_grain: FilmGrain,
    pub(crate) codec: Codec,
    /// The first picture. All others have to match it.
    pub(crate) picture: PictureInfo,
    properties: FrameProperties,
    output: ClipInfo,
}

impl VulkanSource {
    /// Fails with the reason why Vulkan cannot decode the file here.
    pub(crate) fn try_new(file: &mut OwnVideo, settings: &SourceSettings) -> Result<Self, String> {
        let codec = match file.codec() {
            revontulet_demux::Codec::H264 => Codec::H264,
            revontulet_demux::Codec::Hevc => Codec::Hevc,
            revontulet_demux::Codec::Av1 => Codec::Av1,
            revontulet_demux::Codec::Vp9 => Codec::Vp9,
            revontulet_demux::Codec::Vp8 => return Err("GPUs do not decode VP8".to_owned()),
            revontulet_demux::Codec::Ffv1 => return Err("GPUs do not decode FFV1".to_owned()),
        };
        // Before the list, which can take longer.
        let device = VideoDevice::shared().map_err(|error| error.to_string())?;
        device
            .check_decodes_video()
            .map_err(|error| error.to_string())?;
        let source = file.list(settings)?;
        if source.has_film_grain && settings.film_grain == FilmGrain::Keep {
            return Err("it needs film grain".to_owned());
        }
        // Decoding a frame is the only sure sign that the GPU can do it.
        let picture = first_picture(&device, codec, &source)?;
        if picture.allows_film_grain && settings.film_grain == FilmGrain::Keep {
            return Err("it needs film grain".to_owned());
        }
        let shape = frame_shape(&picture)?;
        let count = source.frames.frame_count();
        let mut output = ClipInfo::try_new(shape, count).map_err(|error| error.to_string())?;
        output.frame_rate = stream_description::frame_rate(&source, picture.frame_rate);
        Ok(Self {
            device: describe_device(&device),
            video: Arc::new(Video {
                messages: settings.messages,
                film_grain: settings.film_grain,
                codec,
                properties: stream_description::properties(&source.track, &picture),
                source,
                picture,
                output,
            }),
        })
    }

    /// The device that will decode, for messages.
    pub(crate) fn device(&self) -> &str {
        &self.device
    }
}

fn describe_device(device: &VideoDevice) -> String {
    let warning = if device.is_tested() {
        ""
    } else {
        ", which is untested with this driver"
    };
    format!("Vulkan on {} ({}){warning}", device.name(), device.driver())
}

/// Decodes the first frame and says what it looks like.
fn first_picture(
    device: &Arc<VideoDevice>,
    codec: Codec,
    source: &VideoPackets,
) -> Result<PictureInfo, String> {
    let mut file = source.open_file()?;
    let mut decoder = FrameDecoder::new(device, codec);
    if let Some(header) = source.format.header() {
        decoder.push(0, header).map_err(|error| error.to_string())?;
    }
    let (mut data, mut converted) = (Vec::new(), Vec::new());
    let mut packets = source.packets.iter();
    let mut is_finished = false;
    loop {
        let found = decoder
            .next_frame(&|_| true)
            .map_err(|error| error.to_string())?;
        if let Some(frame) = found {
            if let Some(DecodedPicture::InMainMemory(picture)) = &frame.picture {
                picture.wait().map_err(|error| error.to_string())?;
            }
            return Ok(*frame.info);
        }
        let fed = match packets.next() {
            Some(packet) => {
                file.read_packet(packet, &mut data)
                    .map_err(|error| error.to_string())?;
                source.format.convert(&data, &mut converted)?;
                decoder.push(0, &converted)
            }
            None if is_finished => return Err("no frame comes out".to_owned()),
            None => {
                is_finished = true;
                decoder.finish()
            }
        };
        fed.map_err(|error| error.to_string())?;
    }
}

fn frame_shape(picture: &PictureInfo) -> Result<FrameShape, String> {
    let VisibleRect {
        left,
        top,
        width,
        height,
    } = picture.visible;
    if [left, top, width, height].iter().any(|edge| edge % 2 == 1) || width == 0 || height == 0 {
        return Err(format!(
            "it shows an odd part of its pictures: {width}x{height}"
        ));
    }
    let sample = match picture.bit_depth {
        8 => SampleFormat::U8,
        10 => SampleFormat::U10,
        depth => return Err(format!("it has {depth} bits")),
    };
    Ok(FrameShape::new(
        sample,
        PlaneLayout::Yuv420,
        usize::try_from(width).map_err(|error| error.to_string())?,
        usize::try_from(height).map_err(|error| error.to_string())?,
    ))
}

impl Source for VulkanSource {
    fn name(&self) -> &'static str {
        "source.vulkan"
    }

    fn output(&self) -> &ClipInfo {
        &self.video.output
    }

    fn open(&self) -> revontulet_api::Result<Box<dyn SourceReader>> {
        Ok(Box::new(VulkanReader {
            video: Arc::clone(&self.video),
            running: None,
            was_reopened: false,
        }))
    }
}

/// A decoder at work, and what makes frames of its pictures if they stay on the
/// GPU.
struct OpenVideo {
    running: Running,
    gpu_frames: Option<GpuFrames>,
}

struct VulkanReader {
    video: Arc<Video>,
    running: Option<OpenVideo>,
    /// The device was lost once already.
    was_reopened: bool,
}

impl SourceReader for VulkanReader {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> revontulet_api::Result<Frame> {
        let mut result = self.read_frame(n, context);
        let is_lost = matches!(result, Err(ReadError::DeviceLost));
        if is_lost && internals::gpu_memory(context).is_some() {
            // Those who want the frame use the same device.
            return Err(Error::GpuReset);
        }
        if is_lost && !self.was_reopened {
            self.was_reopened = true;
            message::tell(
                self.video.messages,
                &self.video.source.file,
                "the GPU was reset, opening it again",
            );
            result = self.read_frame(n, context);
        }
        let reason = match result {
            Ok(frame) => return frame,
            Err(ReadError::DeviceLost) => "the GPU was reset".to_owned(),
            Err(ReadError::Other(reason)) => reason,
        };
        Err(Error::Decode {
            file: self.video.source.file.clone(),
            decoder: DECODER,
            frame: n,
            reason: format!("{reason}; Decoder::Ffmpeg uses another decoder"),
        })
    }
}

impl VulkanReader {
    /// The outer error is the decoder's, the inner one the frame's.
    fn read_frame(
        &mut self,
        n: usize,
        context: &RenderContext<'_>,
    ) -> Result<revontulet_api::Result<Frame>, ReadError> {
        let gpu_memory = internals::gpu_memory(context);
        let mut open = match self.running.take() {
            Some(open) => open,
            None => self.video.start(gpu_memory.is_some())?,
        };
        let frame = match (open.running.read(&self.video, n)?, &open.gpu_frames) {
            (DecodedPicture::InMainMemory(picture), _) => {
                self.video.to_frame(n, &picture, context)?
            }
            (DecodedPicture::OnGpu(picture), Some(frames)) if let Some(memory) = gpu_memory => {
                Ok(self.video.to_gpu_frame(n, &picture, frames, memory)?)
            }
            (DecodedPicture::OnGpu(_), _) => {
                unreachable!("a render wants all frames of a source in the same place")
            }
        };
        // Kept only if all went well: a failed decoder starts afresh.
        self.running = Some(open);
        Ok(frame)
    }
}

impl Video {
    /// Opens the file on this thread, and the GPU unless it is open already.
    fn start(&self, stays_on_gpu: bool) -> Result<OpenVideo, ReadError> {
        let file = self.source.open_file().map_err(ReadError::Other)?;
        let gpu_frames = if stays_on_gpu {
            let sample_bytes = self.output.sample.bytes_per_sample();
            Some(GpuFrames::new(sample_bytes)?)
        } else {
            None
        };
        let decoder = match &gpu_frames {
            Some(frames) => FrameDecoder::on_gpu(frames.queue(), self.codec),
            None => FrameDecoder::new(&VideoDevice::shared()?, self.codec),
        };
        Ok(OpenVideo {
            running: Running::new(decoder, file, self),
            gpu_frames,
        })
    }

    fn properties(&self, n: usize) -> FrameProperties {
        let mut properties = self.properties.clone();
        self.source.set_times(n, &mut properties);
        properties
    }

    fn to_gpu_frame(
        &self,
        n: usize,
        picture: &GpuPicture,
        frames: &GpuFrames,
        memory: &Arc<MemoryUse>,
    ) -> Result<Frame, GpuError> {
        let (visible, shape) = (self.picture.visible, self.output.shape());
        frames.frame(picture, visible, shape, self.properties(n), memory)
    }

    fn to_frame(
        &self,
        n: usize,
        picture: &PendingFrame,
        context: &RenderContext<'_>,
    ) -> Result<revontulet_api::Result<Frame>, ReadError> {
        let view = picture.wait()?;
        let mut frame = context.new_frame();
        if let Err(error) = copy_picture(&view, self.picture.visible, &mut frame) {
            return Ok(Err(error));
        }
        *frame.properties_mut() = self.properties(n);
        Ok(Ok(frame.finish()))
    }
}

/// Copies the visible part, with its two chroma channels taken apart.
fn copy_picture(
    view: &FrameView<'_>,
    visible: VisibleRect,
    frame: &mut FrameMut,
) -> revontulet_api::Result<()> {
    let index = |value: u32| usize::try_from(value).expect("at least 32 bits");
    let left = index(visible.left) * view.sample_bytes;
    let top = index(visible.top);
    let row_bytes = view.width * view.sample_bytes;
    let luma = view.luma.chunks_exact(row_bytes).skip(top);
    // Pairs of samples for half the columns: rows are as long as luma rows.
    let chroma = || view.chroma.chunks_exact(row_bytes).skip(top / 2);
    if view.sample_bytes == 1 {
        for (to, from) in frame.rows_mut::<u8>(0)?.zip(luma) {
            to.copy_from_slice(&from[left..left + to.len()]);
        }
        for channel in 0..2 {
            for (to, from) in frame.rows_mut::<u8>(1 + channel)?.zip(chroma()) {
                let (pairs, _) = from[left..].as_chunks::<2>();
                for (to, pair) in to.iter_mut().zip(pairs) {
                    *to = pair[channel];
                }
            }
        }
    } else {
        for (to, from) in frame.rows_mut::<u16>(0)?.zip(luma) {
            let (samples, _) = from[left..].as_chunks::<2>();
            for (to, sample) in to.iter_mut().zip(samples) {
                *to = u16::from_le_bytes(*sample) >> P010_SHIFT;
            }
        }
        for channel in 0..2 {
            for (to, from) in frame.rows_mut::<u16>(1 + channel)?.zip(chroma()) {
                let (pairs, _) = from[left..].as_chunks::<4>();
                for (to, pair) in to.iter_mut().zip(pairs) {
                    let sample = [pair[2 * channel], pair[2 * channel + 1]];
                    *to = u16::from_le_bytes(sample) >> P010_SHIFT;
                }
            }
        }
    }
    Ok(())
}

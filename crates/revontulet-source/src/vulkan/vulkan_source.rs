//! A video file decoded on the GPU.

use std::fs;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::SampleFormat;
use revontulet_api::Source;
use revontulet_api::SourceReader;
use revontulet_demux::Packet;
use revontulet_demux::VideoFile;
use revontulet_vulkan::Codec;
use revontulet_vulkan::FrameDecoder;
use revontulet_vulkan::FrameView;
use revontulet_vulkan::PendingFrame;
use revontulet_vulkan::PictureInfo;
use revontulet_vulkan::VideoDevice;
use revontulet_vulkan::VisibleRect;

use super::running::ReadError;
use super::running::Running;
use super::stream_description;
use crate::FilmGrain;
use crate::Indexing;
use crate::Messages;
use crate::SourceSettings;
use crate::frame_index::FrameIndex;
use crate::index_cache;
use crate::message;
use crate::packet_format::PacketFormat;
use crate::video_index;
use crate::video_index::VideoIndex;

const DECODER: &str = "Vulkan";

/// 10-bit samples are stored in the upper bits of 16.
const P010_SHIFT: u32 = 6;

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
    file: PathBuf,
    messages: Messages,
    pub(crate) film_grain: FilmGrain,
    pub(crate) codec: Codec,
    pub(crate) format: PacketFormat,
    pub(crate) packets: Vec<Packet>,
    /// The number of the frame that each packet shows.
    pub(crate) numbers: Vec<usize>,
    pub(crate) frames: FrameIndex,
    /// The first picture. All others have to match it.
    pub(crate) picture: PictureInfo,
    time_base: Rational,
    properties: FrameProperties,
    output: ClipInfo,
}

impl VulkanSource {
    /// Fails with the reason why Vulkan cannot decode the file here.
    pub(crate) fn try_new(path: &Path, settings: &SourceSettings) -> Result<Self, String> {
        if settings.indexing == Indexing::Decode {
            return Err("Indexing::Decode needs FFmpeg".to_owned());
        }
        let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("it is not a file".to_owned());
        }
        let mut file = VideoFile::open(path).map_err(|error| error.to_string())?;
        let track = file.track().clone();
        let format = PacketFormat::from_setup(track.codec, &track.setup)?;
        // Before the index, which can take longer.
        let device = VideoDevice::open().map_err(|error| error.to_string())?;
        let index = index_cache::load_or_build(
            path,
            &metadata,
            settings,
            || Ok(video_index::VERSION.to_owned()),
            || VideoIndex::build(&mut file, &format).map_err(|error| error.to_string()),
        )?;
        let frames = index
            .frames()
            .ok_or("its packets do not tell which frames come out")?;
        if index.has_film_grain && settings.film_grain == FilmGrain::Keep {
            return Err("it needs film grain".to_owned());
        }
        let codec = match track.codec {
            revontulet_demux::Codec::H264 => Codec::H264,
            revontulet_demux::Codec::Hevc => Codec::Hevc,
            revontulet_demux::Codec::Av1 => Codec::Av1,
            revontulet_demux::Codec::Vp9 => Codec::Vp9,
        };
        let device = Rc::new(device);
        // Decoding a frame is the only sure sign that the GPU can do it.
        let picture = first_picture(&device, codec, &mut file, &format, &index.packets)?;
        if picture.allows_film_grain && settings.film_grain == FilmGrain::Keep {
            return Err("it needs film grain".to_owned());
        }
        let shape = frame_shape(&picture)?;
        let base = track.time_base;
        let time_base = Rational::new(base.numerator.into(), base.denominator.into());
        let time_base = time_base.reduced().ok_or("it has no time base")?;
        let mut output =
            ClipInfo::try_new(shape, frames.frame_count()).map_err(|error| error.to_string())?;
        output.frame_rate = stream_description::frame_rate(&track, &picture, &frames, time_base);
        let numbers = numbers(&index.packets, &frames);
        Ok(Self {
            device: describe_device(&device),
            video: Arc::new(Video {
                file: path.to_owned(),
                messages: settings.messages,
                film_grain: settings.film_grain,
                codec,
                format,
                packets: index.packets,
                numbers,
                frames,
                picture,
                time_base,
                properties: stream_description::properties(&track, &picture),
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
    device: &Rc<VideoDevice>,
    codec: Codec,
    file: &mut VideoFile<BufReader<File>>,
    format: &PacketFormat,
    packets: &[Packet],
) -> Result<PictureInfo, String> {
    let mut decoder = FrameDecoder::new(device, codec);
    if let Some(header) = format.header() {
        decoder.push(0, header).map_err(|error| error.to_string())?;
    }
    let (mut data, mut converted) = (Vec::new(), Vec::new());
    let mut packets = packets.iter();
    let mut is_finished = false;
    loop {
        let found = decoder
            .next_frame(&|_| true)
            .map_err(|error| error.to_string())?;
        if let Some(frame) = found {
            if let Some(picture) = &frame.picture {
                picture.wait().map_err(|error| error.to_string())?;
            }
            return Ok(*frame.info);
        }
        let fed = match packets.next() {
            Some(packet) => {
                file.read_packet(packet, &mut data)
                    .map_err(|error| error.to_string())?;
                format.convert(&data, &mut converted)?;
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

/// The number of the frame that each packet shows.
fn numbers(packets: &[Packet], frames: &FrameIndex) -> Vec<usize> {
    let mut order: Vec<usize> = (0..packets.len()).collect();
    order.sort_unstable_by_key(|&packet| packets[packet].time);
    debug_assert_eq!(
        order.len(),
        frames.frame_count(),
        "one frame for each packet"
    );
    let mut numbers = vec![0; packets.len()];
    for (number, packet) in order.into_iter().enumerate() {
        numbers[packet] = number;
    }
    numbers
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

struct VulkanReader {
    video: Arc<Video>,
    running: Option<Running>,
    /// The device was lost once already.
    was_reopened: bool,
}

impl SourceReader for VulkanReader {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> revontulet_api::Result<Frame> {
        let mut result = self.read_frame(n, context);
        if matches!(result, Err(ReadError::DeviceLost)) && !self.was_reopened {
            self.was_reopened = true;
            message::tell(
                self.video.messages,
                &self.video.file,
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
            file: self.video.file.clone(),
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
        let mut running = match self.running.take() {
            Some(running) => running,
            None => self.video.start()?,
        };
        let picture = running.read(&self.video, n)?;
        let frame = self.video.to_frame(n, &picture, context)?;
        // Kept only if all went well: a failed decoder starts afresh.
        self.running = Some(running);
        Ok(frame)
    }
}

impl Video {
    /// The packet that shows this frame.
    pub(crate) fn packet_of(&self, frame: usize) -> usize {
        let place = self.numbers.iter().position(|&number| number == frame);
        place.expect("every frame has a packet")
    }

    /// Opens the GPU and the file on this thread.
    fn start(&self) -> Result<Running, ReadError> {
        let device = Rc::new(VideoDevice::open()?);
        Ok(Running::new(&device, VideoFile::open(&self.file)?, self))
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
        let properties = frame.properties_mut();
        *properties = self.properties.clone();
        properties.timestamp = self.frames.time(n).and_then(|time| self.seconds(time));
        properties.duration = self.frames.duration(n).and_then(|time| self.seconds(time));
        Ok(Ok(frame.finish()))
    }

    fn seconds(&self, time: i64) -> Option<Rational> {
        let base = self.time_base;
        Rational::new(time.checked_mul(base.numerator)?, base.denominator).reduced()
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

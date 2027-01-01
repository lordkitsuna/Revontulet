//! A video file decoded on the CPU.

use std::sync::Arc;

use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::RenderContext;
use revontulet_api::Source;
use revontulet_api::SourceReader;
use revontulet_demux::Codec;
use revontulet_vulkan::HdrMetadata;
use revontulet_vulkan::PictureInfo;
use revontulet_vulkan::StreamColour;
use revontulet_vulkan::VisibleRect;

use super::cpu_decoder;
use super::cpu_picture::CpuPicture;
use super::running;
use super::running::Running;
use crate::FilmGrain;
use crate::SourceSettings;
use crate::stream_description;
use crate::video_packets::OwnVideo;
use crate::video_packets::VideoPackets;

/// H.273's code for the colours of RGB.
const RGB_MATRIX: u8 = 0;
/// H.273's code for BT.601 at 625 lines, which is what VP8 uses.
const BT601_MATRIX: u8 = 5;
/// Where the compressed header starts in a VP8 keyframe (RFC 6386, 9.1).
const VP8_HEADER: usize = 10;

/// A video file decoded on the CPU.
#[derive(Clone, Debug)]
pub(crate) struct CpuSource {
    // Shared with the readers, which outlive a call to `open`.
    video: Arc<Video>,
}

/// What stays the same while a video is read.
#[derive(Debug)]
struct Video {
    source: Arc<VideoPackets>,
    film_grain: FilmGrain,
    properties: FrameProperties,
    output: ClipInfo,
}

impl CpuSource {
    /// Fails with the reason why the CPU decoders cannot decode the file.
    pub(crate) fn try_new(file: &mut OwnVideo, settings: &SourceSettings) -> Result<Self, String> {
        let source = file.list(settings)?;
        let first = describe(&source)?;
        let matrix = first.colour.matrix.or(source.track.colour.matrix);
        if matrix == Some(RGB_MATRIX) {
            return Err("it is RGB".to_owned());
        }
        if source.has_film_grain && settings.film_grain == FilmGrain::Keep {
            return Err("it needs film grain".to_owned());
        }
        // Decoding a frame is the only sure sign that it can be done.
        let mut running = Running::try_new(&source, settings.film_grain)?;
        let picture = running.read(&source, 0)?;
        let count = source.frames.frame_count();
        let mut output =
            ClipInfo::try_new(picture.shape, count).map_err(|error| error.to_string())?;
        output.frame_rate = stream_description::frame_rate(&source, first.frame_rate);
        let mut properties = stream_description::properties(&source.track, &first);
        properties.field_order = running.field_order();
        Ok(Self {
            video: Arc::new(Video {
                source,
                film_grain: settings.film_grain,
                properties,
                output,
            }),
        })
    }

    /// The decoder's name, for messages.
    pub(crate) fn decoder(&self) -> &'static str {
        self.video.decoder()
    }
}

/// Reads the first packet's headers.
fn describe(source: &VideoPackets) -> Result<PictureInfo, String> {
    let mut data = Vec::new();
    let packet = source.packets.first().ok_or("it has no packets")?;
    source
        .open_file()?
        .read_packet(packet, &mut data)
        .map_err(|error| error.to_string())?;
    let Some(mut follower) = running::follower(source.track.codec) else {
        return Ok(describe_simple(source.track.codec, &data));
    };
    if let Some(header) = source.format.header() {
        follower.push(header).map_err(running::reason)?;
    }
    let mut converted = Vec::new();
    source.format.convert(&data, &mut converted)?;
    follower.push(&converted).map_err(running::reason)?;
    let info = follower.info().copied();
    info.ok_or_else(|| "its first packet holds no picture".to_owned())
}

/// What VP8 and FFV1 say, which is little. Their decoders tell the size.
fn describe_simple(codec: Codec, first_packet: &[u8]) -> PictureInfo {
    let mut colour = StreamColour::default();
    if codec == Codec::Vp8 {
        colour.matrix = Some(BT601_MATRIX);
        // `clamping_type`, the second of two even chances in the arithmetic
        // code, after a 0. It means that the full range is used.
        let bits = first_packet.get(VP8_HEADER).copied().unwrap_or_default();
        colour.is_full_range = Some(bits & 0xC0 == 0x40);
    }
    PictureInfo {
        visible: VisibleRect {
            left: 0,
            top: 0,
            width: 0,
            height: 0,
        },
        bit_depth: 0,
        pixel_aspect: None,
        colour,
        hdr: HdrMetadata::default(),
        frame_rate: None,
        allows_film_grain: false,
    }
}

impl Source for CpuSource {
    fn name(&self) -> &'static str {
        "source.cpu"
    }

    fn output(&self) -> &ClipInfo {
        &self.video.output
    }

    fn open(&self) -> revontulet_api::Result<Box<dyn SourceReader>> {
        Ok(Box::new(CpuReader {
            video: Arc::clone(&self.video),
            running: None,
        }))
    }
}

struct CpuReader {
    video: Arc<Video>,
    running: Option<Running>,
}

impl SourceReader for CpuReader {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> revontulet_api::Result<Frame> {
        let video = Arc::clone(&self.video);
        let picture = self.read_picture(n).map_err(|reason| {
            Error::decode(
                video.source.file.clone(),
                video.decoder(),
                n,
                format!("{reason}; Decoder::Ffmpeg uses another decoder"),
            )
        })?;
        let mut frame = context.new_frame();
        picture.copy_to(&mut frame)?;
        let properties = frame.properties_mut();
        *properties = video.properties.clone();
        video.source.set_times(n, properties);
        Ok(frame.finish())
    }
}

impl CpuReader {
    fn read_picture(&mut self, n: usize) -> Result<CpuPicture, String> {
        let video = &self.video;
        let mut running = match self.running.take() {
            Some(running) => running,
            None => Running::try_new(&video.source, video.film_grain)?,
        };
        let picture = running.read(&video.source, n)?;
        if picture.shape != video.output.shape() {
            return Err("the picture format changes here".to_owned());
        }
        // Kept only if all went well: a failed decoder starts afresh.
        self.running = Some(running);
        Ok(picture)
    }
}

impl Video {
    fn decoder(&self) -> &'static str {
        cpu_decoder::name(self.source.track.codec)
    }
}

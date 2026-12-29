//! `Running`: a decoder at work somewhere in a video.

use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::sync::Arc;

use revontulet_demux::DemuxError;
use revontulet_demux::VideoFile;
use revontulet_vulkan::DecodeError;
use revontulet_vulkan::FrameDecoder;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::OutputFrame;
use revontulet_vulkan::PendingFrame;
use revontulet_vulkan::PictureInfo;
use revontulet_vulkan::VideoDevice;
use revontulet_vulkan::VideoError;

use super::vulkan_source::Video;
use crate::FilmGrain;
use crate::frame_index::Start;

/// Frames kept in work beyond the one asked for while frames are read in
/// order, so that the GPU does not wait for the rest of the script.
const FRAMES_AHEAD: usize = 3;

/// Why a frame could not be decoded.
#[derive(Debug)]
pub(crate) enum ReadError {
    /// The GPU was reset. Starting over may help.
    DeviceLost,
    Other(String),
}

impl From<VideoError> for ReadError {
    fn from(error: VideoError) -> Self {
        match error {
            VideoError::Gpu(GpuError::DeviceLost { .. }) => Self::DeviceLost,
            error => Self::Other(error.to_string()),
        }
    }
}

impl From<GpuError> for ReadError {
    fn from(error: GpuError) -> Self {
        VideoError::from(error).into()
    }
}

impl From<DecodeError> for ReadError {
    fn from(error: DecodeError) -> Self {
        VideoError::from(error).into()
    }
}

impl From<DemuxError> for ReadError {
    fn from(error: DemuxError) -> Self {
        Self::Other(error.to_string())
    }
}

/// A frame that the decoder has handed out.
struct ReadyFrame {
    number: usize,
    picture: PendingFrame,
}

/// A decoder at work somewhere in a video.
pub(crate) struct Running {
    file: VideoFile<BufReader<File>>,
    decoder: FrameDecoder,
    /// The packet that is fed next.
    next_packet: usize,
    all_fed: bool,
    /// The frame that decoding started at. What comes out before it leans on
    /// frames that were not decoded.
    start: usize,
    /// The frame that has to come out next.
    next_frame: usize,
    /// The frame that was read last.
    last_read: Option<usize>,
    ready: VecDeque<ReadyFrame>,
    /// What went wrong with `next_frame`, found out before it was asked for.
    failure: Option<ReadError>,
    /// Buffers used again for each packet.
    packet: Vec<u8>,
    converted: Vec<u8>,
}

impl Running {
    /// Gets ready to decode, without decoding anything yet.
    pub(crate) fn new(
        device: &Arc<VideoDevice>,
        file: VideoFile<BufReader<File>>,
        video: &Video,
    ) -> Self {
        Self {
            file,
            decoder: FrameDecoder::new(device, video.codec),
            next_packet: 0,
            // Nothing can be read on from here, so the first read starts.
            all_fed: true,
            start: 0,
            next_frame: video.source.frames.frame_count(),
            last_read: None,
            ready: VecDeque::new(),
            failure: None,
            packet: Vec::new(),
            converted: Vec::new(),
        }
    }

    /// Decodes up to frame `n`.
    pub(crate) fn read(&mut self, video: &Video, n: usize) -> Result<PendingFrame, ReadError> {
        self.ready.retain(|ready| ready.number >= n);
        let position = self
            .ready
            .front()
            .map_or(self.next_frame, |ready| ready.number);
        let start = video.source.frames.start_for(n);
        let reads_on = position <= n
            && match start {
                Start::Beginning => true,
                Start::Keyframe(keyframe) => keyframe <= self.next_frame,
            };
        if !reads_on {
            self.start_at(video, start)?;
        }
        let in_order = n
            .checked_sub(1)
            .is_some_and(|before| self.last_read == Some(before));
        let ahead = if in_order { FRAMES_AHEAD } else { 0 };
        while self.next_frame
            <= n.saturating_add(ahead)
                .min(video.source.frames.frame_count() - 1)
        {
            let is_ready = self.next_frame > n;
            let result = match self.failure.take() {
                Some(error) => Err(error),
                None => self.decode_next(video, n),
            };
            match result {
                Ok(()) => {}
                Err(error) if is_ready => {
                    // Frames before it are still good.
                    self.failure = Some(error);
                    break;
                }
                Err(error) => return Err(error),
            }
        }
        self.last_read = Some(n);
        match self.ready.pop_front() {
            Some(ready) if ready.number == n => Ok(ready.picture),
            _ => Err(ReadError::Other("the frame did not come out".to_owned())),
        }
    }

    fn start_at(&mut self, video: &Video, start: Start) -> Result<(), ReadError> {
        self.ready.clear();
        self.failure = None;
        let point = video.source.start(start);
        self.start = point.frame;
        self.next_frame = point.frame;
        self.next_packet = point.packet;
        self.all_fed = false;
        self.decoder.restart();
        if let Some(header) = video.source.format.header() {
            self.decoder.push(0, header)?;
        }
        Ok(())
    }

    fn decode_next(&mut self, video: &Video, n: usize) -> Result<(), ReadError> {
        let frame = self.next_output(video, n)?;
        self.accept(video, n, frame)
    }

    /// Feeds packets until a frame comes out.
    fn next_output(&mut self, video: &Video, n: usize) -> Result<OutputFrame, ReadError> {
        let is_wanted = |number: u64| usize::try_from(number).is_ok_and(|number| number >= n);
        loop {
            if let Some(frame) = self.decoder.next_frame(&is_wanted)? {
                return Ok(frame);
            }
            if self.all_fed {
                let next = self.next_frame;
                return Err(ReadError::Other(format!(
                    "the video ends before frame {next}"
                )));
            }
            match video.source.packets.get(self.next_packet) {
                Some(packet) => {
                    self.file.read_packet(packet, &mut self.packet)?;
                    video
                        .source
                        .format
                        .convert(&self.packet, &mut self.converted)
                        .map_err(|reason| ReadError::Other(reason.to_owned()))?;
                    let number = video.source.numbers[self.next_packet];
                    let number = number.expect("only VP8 has hidden packets");
                    self.next_packet += 1;
                    self.decoder.push(number as u64, &self.converted)?;
                }
                None => {
                    self.decoder.finish()?;
                    self.all_fed = true;
                }
            }
        }
    }

    /// Checks that a frame is the one that has to come next, and keeps it if
    /// it is wanted.
    fn accept(&mut self, video: &Video, n: usize, frame: OutputFrame) -> Result<(), ReadError> {
        let number = usize::try_from(frame.timestamp).unwrap_or(usize::MAX);
        if number < self.start {
            return Ok(());
        }
        let other = |reason: String| Err(ReadError::Other(reason));
        if number != self.next_frame {
            return other(format!(
                "frame {number} came out where frame {} belongs",
                self.next_frame
            ));
        }
        if !has_same_format(&frame.info, &video.picture) {
            return other(format!("the picture format changes at frame {number}"));
        }
        if number >= n && frame.has_film_grain && video.film_grain == FilmGrain::Keep {
            return other(format!("frame {number} needs film grain"));
        }
        self.next_frame += 1;
        match frame.picture {
            Some(picture) => self.ready.push_back(ReadyFrame { number, picture }),
            None if number >= n => return other(format!("frame {number} was not copied")),
            None => {}
        }
        Ok(())
    }
}

fn has_same_format(left: &PictureInfo, right: &PictureInfo) -> bool {
    left.visible == right.visible && left.bit_depth == right.bit_depth
}

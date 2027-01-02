//! `VideoPackets`: a file that this project reads itself, with its packets and
//! the frames they show.

use std::fs;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use revontulet_api::FrameProperties;
use revontulet_api::Rational;
use revontulet_demux::Codec;
use revontulet_demux::Packet;
use revontulet_demux::VideoFile;
use revontulet_demux::VideoTrack;

use crate::Indexing;
use crate::SourceSettings;
use crate::frame_index::FrameIndex;
use crate::frame_index::Start;
use crate::index_cache;
use crate::message;
use crate::packet_format::PacketFormat;
use crate::video_index;
use crate::video_index::VideoIndex;

/// What stays the same while a file is read.
#[derive(Debug)]
pub(crate) struct VideoPackets {
    pub(crate) file: PathBuf,
    pub(crate) track: VideoTrack,
    pub(crate) format: PacketFormat,
    /// In the order they are decoded.
    pub(crate) packets: Vec<Packet>,
    /// The number of the frame that each packet shows, if it shows one.
    pub(crate) numbers: Vec<Option<usize>>,
    /// The packet that shows each frame.
    positions: Vec<usize>,
    pub(crate) frames: FrameIndex,
    /// A keyframe asks for film grain. AV1 says so elsewhere.
    pub(crate) has_film_grain: bool,
    pub(crate) time_base: Rational,
}

/// A file that is being opened. Our decoders try it one after the other.
pub(crate) struct OwnVideo {
    path: PathBuf,
    metadata: fs::Metadata,
    file: VideoFile<BufReader<File>>,
    track: VideoTrack,
    /// Taken by the list.
    format: Option<PacketFormat>,
    listed: Option<Result<Arc<VideoPackets>, String>>,
}

impl OwnVideo {
    /// Reads the file's header. Fails with the reason why not.
    pub(crate) fn open(path: &Path, settings: &SourceSettings) -> Result<Self, String> {
        if settings.indexing == Indexing::Decode {
            return Err("Indexing::Decode needs FFmpeg".to_owned());
        }
        let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
        if !metadata.is_file() {
            return Err("it is not a file".to_owned());
        }
        let file = VideoFile::open(path).map_err(|error| error.to_string())?;
        let track = file.track().clone();
        let format = PacketFormat::from_setup(track.codec, &track.setup)?;
        Ok(Self {
            path: path.to_owned(),
            metadata,
            file,
            track,
            format: Some(format),
            listed: None,
        })
    }

    pub(crate) fn codec(&self) -> Codec {
        self.track.codec
    }

    /// Lists the packets, or finds the list from last time. This can take
    /// long, so check first what is quick to check. Asking again is quick.
    pub(crate) fn list(&mut self, settings: &SourceSettings) -> Result<Arc<VideoPackets>, String> {
        if let Some(listed) = &self.listed {
            return listed.clone();
        }
        let listed = self.make_list(settings).map(Arc::new);
        self.listed = Some(listed.clone());
        listed
    }

    fn make_list(&mut self, settings: &SourceSettings) -> Result<VideoPackets, String> {
        let format = self.format.take().ok_or("its list was made before")?;
        let index = index_cache::load_or_build(
            &self.path,
            &self.metadata,
            settings,
            || Ok(video_index::VERSION.to_owned()),
            || {
                message::tell_of_listing(&settings.messages, &self.path, &self.metadata);
                VideoIndex::build(&mut self.file, &format).map_err(|error| error.to_string())
            },
        )?;
        let frames = index
            .frames()
            .ok_or("its packets do not tell which frames come out")?;
        let base = self.track.time_base;
        let time_base = Rational::new(base.numerator.into(), base.denominator.into());
        let positions = positions(&index);
        Ok(VideoPackets {
            numbers: numbers(&positions, index.packets.len()),
            positions,
            file: self.path.clone(),
            track: self.track.clone(),
            format,
            packets: index.packets,
            frames,
            has_film_grain: index.has_film_grain,
            time_base: time_base.reduced().ok_or("it has no time base")?,
        })
    }
}

impl VideoPackets {
    /// Opens the file for reading the packets.
    pub(crate) fn open_file(&self) -> Result<VideoFile<BufReader<File>>, String> {
        VideoFile::open(&self.file).map_err(|error| error.to_string())
    }

    /// Where to start decoding: the first packet to read, and the frame it
    /// shows. What comes out before that frame leans on frames that were not
    /// decoded.
    pub(crate) fn start(&self, start: Start) -> StartingPoint {
        match start {
            Start::Beginning => StartingPoint {
                packet: 0,
                frame: 0,
            },
            Start::Keyframe(frame) => StartingPoint {
                packet: self.packet_of(frame),
                frame,
            },
        }
    }

    /// The packet that shows this frame.
    pub(crate) fn packet_of(&self, frame: usize) -> usize {
        self.positions[frame]
    }

    /// Fills in when frame `n` is shown.
    pub(crate) fn set_times(&self, n: usize, properties: &mut FrameProperties) {
        properties.timestamp = self.frames.time(n).and_then(|time| self.seconds(time));
        properties.duration = self.frames.duration(n).and_then(|time| self.seconds(time));
    }

    fn seconds(&self, time: i64) -> Option<Rational> {
        let base = self.time_base;
        Rational::new(time.checked_mul(base.numerator)?, base.denominator).reduced()
    }
}

/// For tests of what happens when a file is not as it should be.
#[cfg(test)]
impl VideoPackets {
    /// The same video, as if this packet had never been written.
    pub(crate) fn without_packet(mut self, position: usize) -> Self {
        self.packets.remove(position);
        let index = VideoIndex {
            packets: self.packets,
            hidden: Vec::new(),
            has_film_grain: self.has_film_grain,
        };
        self.frames = index.frames().expect("the first packet is there");
        self.positions = positions(&index);
        self.numbers = numbers(&self.positions, index.packets.len());
        self.packets = index.packets;
        self
    }

    /// Exchanges the times of two frames.
    pub(crate) fn swap_frames(&mut self, left: usize, right: usize) {
        self.positions.swap(left, right);
        self.numbers = numbers(&self.positions, self.packets.len());
    }
}

/// Where decoding starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StartingPoint {
    pub(crate) packet: usize,
    pub(crate) frame: usize,
}

/// The packets that show a frame, in the order they are shown.
fn positions(index: &VideoIndex) -> Vec<usize> {
    let mut positions: Vec<usize> = index.shown().collect();
    positions.sort_unstable_by_key(|&packet| index.packets[packet].time);
    positions
}

fn numbers(positions: &[usize], packets: usize) -> Vec<Option<usize>> {
    let mut numbers = vec![None; packets];
    for (number, &packet) in positions.iter().enumerate() {
        numbers[packet] = Some(number);
    }
    numbers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_numbered_by_time_without_the_hidden_ones() {
        let packet = |time| Packet {
            offset: 0,
            size: 1,
            time,
            duration: None,
            is_keyframe: time == 0,
        };
        let index = VideoIndex {
            packets: vec![packet(0), packet(80), packet(40), packet(41), packet(120)],
            hidden: vec![2],
            has_film_grain: false,
        };
        let positions = positions(&index);
        assert_eq!(positions, [0, 3, 1, 4]);
        let numbers = numbers(&positions, index.packets.len());
        assert_eq!(numbers, [Some(0), Some(2), None, Some(1), Some(3)]);
        let frames = index.frames().expect("ordinary packets");
        assert_eq!(frames.frame_count(), 4, "one for each shown packet");
    }
}

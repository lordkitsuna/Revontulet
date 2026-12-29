//! `Running`: a decoder at work somewhere in a video.

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;
use std::num::NonZeroUsize;
use std::thread;

use revontulet_api::FieldOrder;
use revontulet_demux::Codec;
use revontulet_demux::VideoFile;
use revontulet_vulkan::DecodeError;
use revontulet_vulkan::StreamFollower;

use super::cpu_decoder;
use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture::CpuPicture;
use crate::FilmGrain;
use crate::frame_index::Start;
use crate::video_packets::VideoPackets;

/// More threads than this do not help any of the decoders.
const MAX_THREADS: usize = 16;
/// Pictures that may wait for one shown before them. Codecs allow 16.
const MAX_WAITING: usize = 32;

/// A decoder at work somewhere in a video. After an error, make a new one.
pub(crate) struct Running {
    file: VideoFile<BufReader<File>>,
    film_grain: FilmGrain,
    decoder: Box<dyn CpuDecoder>,
    /// Reads what the decoder does not tell.
    follower: Option<StreamFollower>,
    /// The packet that is fed next.
    next_packet: usize,
    /// The decoder handed out all it held and cannot go on.
    has_ended: bool,
    /// The frame after the one read last. `None` if nothing was read yet.
    next_frame: Option<usize>,
    /// Pictures from `next_frame` on.
    ready: BTreeMap<usize, CpuPicture>,
    /// Frames from `next_frame` on that need film grain the decoder leaves out.
    without_grain: BTreeSet<usize>,
    /// Buffers used again for each packet.
    packet: Vec<u8>,
    converted: Vec<u8>,
    output: Vec<ReadyPicture>,
}

/// The follower for a codec, if there is one.
pub(crate) fn follower(codec: Codec) -> Option<StreamFollower> {
    let codec = match codec {
        Codec::H264 => revontulet_vulkan::Codec::H264,
        Codec::Hevc => revontulet_vulkan::Codec::Hevc,
        Codec::Av1 => revontulet_vulkan::Codec::Av1,
        Codec::Vp9 => revontulet_vulkan::Codec::Vp9,
        Codec::Vp8 | Codec::Ffv1 => return None,
    };
    Some(StreamFollower::new(codec))
}

/// Why the follower stopped. Its own words are about the GPU.
pub(crate) fn reason(error: DecodeError) -> String {
    match error {
        DecodeError::Unsupported(feature) => format!("not supported: {feature}"),
        error @ DecodeError::InvalidStream(_) => error.to_string(),
    }
}

fn missing() -> String {
    "the frame did not come out".to_owned()
}

fn new_decoder(
    source: &VideoPackets,
    film_grain: FilmGrain,
) -> Result<Box<dyn CpuDecoder>, String> {
    let threads = thread::available_parallelism().map_or(1, NonZeroUsize::get);
    cpu_decoder::open(source, film_grain, threads.min(MAX_THREADS))
}

impl Running {
    /// Gets ready to decode, without decoding anything yet.
    pub(crate) fn try_new(source: &VideoPackets, film_grain: FilmGrain) -> Result<Self, String> {
        Ok(Self {
            file: source.open_file()?,
            film_grain,
            decoder: new_decoder(source, film_grain)?,
            follower: None,
            next_packet: 0,
            has_ended: false,
            next_frame: None,
            ready: BTreeMap::new(),
            without_grain: BTreeSet::new(),
            packet: Vec::new(),
            converted: Vec::new(),
            output: Vec::new(),
        })
    }

    /// The field order of the picture decoded last.
    pub(crate) fn field_order(&self) -> FieldOrder {
        self.decoder.field_order()
    }

    /// Decodes up to frame `n`. Fails with a reason.
    pub(crate) fn read(&mut self, source: &VideoPackets, n: usize) -> Result<CpuPicture, String> {
        let result = self.read_ahead(source, n);
        if result.is_ok() || self.decoder.delay() == 0 || self.decoder.is_out_of_order() {
            return result;
        }
        // The damage may be in a later packet, read only to get this frame out.
        self.start_at(source, source.frames.start_for(n))?;
        self.next_frame = Some(n);
        while self.next_packet <= source.packet_of(n) {
            self.feed(source, n)?;
        }
        self.finish(n)?;
        self.take(n)?.ok_or_else(missing)
    }

    /// Decodes until frame `n` comes out.
    fn read_ahead(&mut self, source: &VideoPackets, n: usize) -> Result<CpuPicture, String> {
        let start = source.frames.start_for(n);
        let reads_on = self.next_frame.is_some_and(|next| {
            let is_near = match start {
                Start::Beginning => true,
                Start::Keyframe(keyframe) => keyframe <= next,
            };
            next <= n && (self.ready.contains_key(&n) || (is_near && !self.has_ended))
        });
        if !reads_on {
            self.start_at(source, start)?;
        }
        self.next_frame = Some(n);
        self.ready = self.ready.split_off(&n);
        self.without_grain = self.without_grain.split_off(&n);
        let last_packet = source
            .packet_of(n)
            .saturating_add(self.decoder.delay())
            .min(source.packets.len() - 1);
        loop {
            if let Some(picture) = self.take(n)? {
                return Ok(picture);
            }
            if self.next_packet <= last_packet {
                self.feed(source, n)?;
            } else if self.next_packet == source.packets.len() && !self.has_ended {
                self.finish(n)?;
            } else {
                return Err(missing());
            }
        }
    }

    /// Frame `n`, if it came out.
    fn take(&mut self, n: usize) -> Result<Option<CpuPicture>, String> {
        let Some(picture) = self.ready.remove(&n) else {
            return Ok(None);
        };
        if self.without_grain.contains(&n) {
            return Err("it needs film grain, which this decoder does not add".to_owned());
        }
        self.next_frame = Some(n + 1);
        Ok(Some(picture))
    }

    /// Gets the last pictures out. The decoder cannot go on after this.
    fn finish(&mut self, n: usize) -> Result<(), String> {
        self.has_ended = true;
        self.decoder.finish(&mut self.output)?;
        self.keep(n)
    }

    fn start_at(&mut self, source: &VideoPackets, start: Start) -> Result<(), String> {
        if self.next_packet > 0 {
            self.decoder = new_decoder(source, self.film_grain)?;
        }
        self.ready.clear();
        self.without_grain.clear();
        self.output.clear();
        self.next_packet = source.start(start).packet;
        self.has_ended = false;
        self.follower = follower(source.track.codec);
        if let (Some(follower), Some(header)) = (&mut self.follower, source.format.header()) {
            follower.push(header).map_err(reason)?;
        }
        Ok(())
    }

    /// Decodes the next packet and keeps what comes out from frame `n` on.
    fn feed(&mut self, source: &VideoPackets, n: usize) -> Result<(), String> {
        let packet = &source.packets[self.next_packet];
        let number = source.numbers[self.next_packet];
        self.next_packet += 1;
        self.file
            .read_packet(packet, &mut self.packet)
            .map_err(|error| error.to_string())?;
        source.format.convert(&self.packet, &mut self.converted)?;
        let mut picture_order = None;
        if let Some(follower) = &mut self.follower {
            // First: it turns down what the decoder would get wrong.
            follower.push(&self.converted).map_err(reason)?;
            picture_order = follower.picture_order();
            if follower.may_hide_pictures() {
                return Err("some of its pictures may be hidden".to_owned());
            }
            if let Some(number) = number.filter(|number| *number >= n)
                && follower.wants_film_grain()
                && self.film_grain == FilmGrain::Keep
            {
                self.without_grain.insert(number);
            }
        }
        let packet = CodedPacket {
            number,
            data: &self.converted,
            picture_order,
        };
        self.decoder.decode(packet, &mut self.output)?;
        self.keep(n)
    }

    /// Frames before `n` are not wanted. Those before the start of decoding,
    /// which may be wrong, are among them.
    fn keep(&mut self, n: usize) -> Result<(), String> {
        for ReadyPicture { number, picture } in self.output.drain(..) {
            if number >= n {
                picture.check()?;
                self.ready.insert(number, picture);
            }
        }
        // A decoder that puts frames in order may hand out all it holds at once.
        if self.ready.len() > MAX_WAITING + self.decoder.delay() {
            return Err("its frames are stored too far out of order".to_owned());
        }
        Ok(())
    }
}

/// Errors have to be errors, not wrong frames.
#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use super::*;
    use crate::IndexCache;
    use crate::SourceSettings;
    use crate::video_packets::OwnVideo;

    /// Keyframes are 12 packets apart. This one is in the third group.
    const LATE_PACKET: usize = 28;

    fn clip(name: &str) -> VideoPackets {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video");
        let settings = SourceSettings {
            index_cache: IndexCache::Off,
            ..SourceSettings::default()
        };
        let mut file = OwnVideo::open(&folder.join(name), &settings).expect("a test clip");
        let listed = file.list(&settings).expect("a test clip");
        drop(file);
        Arc::into_inner(listed).expect("the only one")
    }

    /// Reads every frame in order, starting afresh after errors.
    fn read_all(source: &VideoPackets) -> Vec<Result<CpuPicture, String>> {
        let mut running = None;
        let mut frames = Vec::new();
        for n in 0..source.frames.frame_count() {
            let mut current = running.take().unwrap_or_else(|| {
                Running::try_new(source, FilmGrain::Keep).expect("the setup record is sound")
            });
            let frame = current.read(source, n);
            if frame.is_ok() {
                running = Some(current);
            }
            frames.push(frame);
        }
        frames
    }

    #[test]
    fn damage_spares_the_frames_before_it() {
        // VP8 and VP9 have nothing that tells when a packet is cut short.
        for name in [
            "h264_bframes.mkv",
            "hevc_open_gop.mkv",
            "av1_plain.mkv",
            "ffv1_10bit.mkv",
        ] {
            let mut source = clip(name);
            let sound = read_all(&source);
            source.packets[LATE_PACKET].size /= 2;
            let damaged = read_all(&source);
            for (n, frame) in damaged.iter().enumerate() {
                let is_before = source.packet_of(n) < LATE_PACKET;
                assert!(!is_before || frame.is_ok(), "{name}, frame {n}: {frame:?}");
                assert!(
                    frame.is_err() || *frame == sound[n],
                    "{name}, frame {n} is wrong"
                );
            }
            let hit = source.numbers[LATE_PACKET].expect("a shown frame");
            assert!(damaged[hit].is_err(), "{name}, frame {hit}");
        }
    }

    #[test]
    fn a_missing_reference_is_an_error() {
        let name = "h264_bframes.mkv";
        let sound = read_all(&clip(name));
        // The one after a keyframe: every frame of the group leans on it.
        let lost = 25;
        let source = clip(name);
        let number = source.numbers[lost].expect("a shown frame");
        let source = source.without_packet(lost);
        let mut errors = 0;
        for (n, frame) in read_all(&source).iter().enumerate() {
            let original = n + usize::from(n >= number);
            match frame {
                Ok(_) => assert_eq!(*frame, sound[original], "frame {n}"),
                Err(_) => errors += 1,
            }
        }
        assert!(errors > 0, "the gap was not noticed");
    }

    #[test]
    fn times_that_contradict_the_order_are_an_error() {
        let mut source = clip("h264_bframes.mkv");
        let sound = read_all(&source);
        source.swap_frames(20, 21);
        let frames = read_all(&source);
        assert!(frames[20].is_err(), "it would be the next frame");
        for (n, frame) in frames.iter().enumerate() {
            let is_right = *frame == sound[n];
            assert!(frame.is_err() || is_right, "frame {n} is wrong");
        }
    }
}

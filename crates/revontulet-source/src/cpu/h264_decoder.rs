//! H.264 with `rust_h264`.

use std::collections::BTreeMap;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use revontulet_api::PlaneLayout;
use rust_h264::decoder::ChromaFormat;
use rust_h264::decoder::Frame;
use rust_h264::nal;
use rust_h264::nal::NalUnitType;
use rust_h264::threading::ThreadedDecoder;

use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture;
use super::cpu_picture::CpuPicture;
use super::cpu_picture::CpuPlane;
use super::cpu_picture::Samples;

/// Pictures that wait to be put in order. The most that H.264 allows.
const REORDERED: usize = 16;
/// An access unit delimiter, which only makes the decoder look for pictures
/// that are done.
const DELIMITER: [u8; 5] = [0, 0, 1, 9, 0xF0];
/// How long to sleep while there is none.
const PAUSE: Duration = Duration::from_micros(200);
/// Even an enormous picture takes less.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

pub(crate) struct H264Decoder {
    decoder: ThreadedDecoder,
    /// The pictures that are not out yet, by sequence and frame number, with
    /// their picture order counts. They come out in this order.
    waiting: BTreeMap<(usize, usize), i32>,
    /// Counts the refreshes, before which everything earlier comes out.
    sequence: usize,
    is_out_of_order: bool,
}

impl H264Decoder {
    pub(crate) fn try_new(header: &[u8], threads: usize) -> Result<Self, String> {
        let mut decoder = ThreadedDecoder::with_max_depth(threads, REORDERED);
        for unit in nal::parse_annex_b(header) {
            decoder
                .decode_nal(&unit)
                .map_err(|error| error.to_string())?;
        }
        Ok(Self {
            decoder,
            waiting: BTreeMap::new(),
            sequence: 0,
            is_out_of_order: false,
        })
    }

    /// Pictures that may be on their way: waiting for their order, in work and
    /// still open.
    fn most_waiting(&self) -> usize {
        REORDERED + self.decoder.threads() + 1
    }

    /// Lets the threads catch up. Without this, how many packets it takes until
    /// a picture comes out would be a matter of luck.
    fn catch_up(&mut self, ready: &mut Vec<ReadyPicture>) -> Result<(), String> {
        let start = Instant::now();
        while self.waiting.len() > self.most_waiting() {
            if start.elapsed() > LONGEST_WAIT {
                return Err("a picture takes too long".to_owned());
            }
            thread::sleep(PAUSE);
            for unit in nal::parse_annex_b(&DELIMITER) {
                let frames = self.decoder.decode_nal(&unit);
                self.hand_out(frames.map_err(|error| error.to_string())?, ready)?;
            }
        }
        Ok(())
    }

    fn hand_out(
        &mut self,
        frames: Vec<Frame>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        for frame in frames {
            let next = self.waiting.pop_first();
            let ((_, number), order) = next.ok_or("an extra frame came out")?;
            if frame.pic_order_cnt != order {
                self.is_out_of_order = true;
                return Err(format!("another frame came out where {number} belongs"));
            }
            ready.push(ReadyPicture {
                number,
                picture: to_picture(frame)?,
            });
        }
        Ok(())
    }
}

impl CpuDecoder for H264Decoder {
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        let units = nal::parse_annex_b(packet.data);
        let mut slices = units.iter().filter(|unit| {
            matches!(
                unit.nal_unit_type,
                NalUnitType::Slice | NalUnitType::SliceIdr
            )
        });
        let slice = slices.next().ok_or("a packet without a picture")?;
        if slices.next().is_some() {
            // `rust_h264` does not tell when it leaves out a damaged slice, as
            // long as another one of the picture is good.
            return Err("its pictures have several slices".to_owned());
        }
        // `first_mb_in_slice` is not 0.
        if slice.rbsp.first().is_none_or(|byte| byte & 0x80 == 0) {
            return Err("a picture lacks its start".to_owned());
        }
        self.sequence += usize::from(slice.nal_unit_type == NalUnitType::SliceIdr);
        let number = packet.number.ok_or("a hidden H.264 packet")?;
        let order = packet.picture_order.ok_or("a picture without an order")?;
        self.waiting.insert((self.sequence, number), order);
        for unit in &units {
            let frames = self
                .decoder
                .decode_nal(unit)
                .map_err(|error| error.to_string())?;
            self.hand_out(frames, ready)?;
        }
        self.catch_up(ready)
    }

    fn finish(&mut self, ready: &mut Vec<ReadyPicture>) -> Result<(), String> {
        let frames = self.decoder.flush();
        // One is missing if its decoding failed, and which one is not certain.
        if frames.len() != self.waiting.len() {
            return Err("a picture is damaged".to_owned());
        }
        self.hand_out(frames, ready)
    }

    fn is_out_of_order(&self) -> bool {
        self.is_out_of_order
    }

    fn delay(&self) -> usize {
        // Earlier frames may come out first, even those fed later.
        self.most_waiting() + REORDERED
    }
}

fn to_picture(frame: Frame) -> Result<CpuPicture, String> {
    let sample = cpu_picture::sample_format(frame.bit_depth)?;
    let layout = match frame.chroma_format {
        ChromaFormat::Yuv420 => PlaneLayout::Yuv420,
        ChromaFormat::Yuv422 => PlaneLayout::Yuv422,
    };
    let shape = cpu_picture::shape(sample, layout, frame.width, frame.height);
    let is_wide = frame.bytes_per_sample() == 2;
    let planes = [frame.y, frame.u, frame.v].into_iter().enumerate();
    let planes = planes.map(|(number, samples)| CpuPlane {
        samples: if is_wide {
            Samples::BytePairs(samples)
        } else {
            Samples::Bytes(samples)
        },
        stride: cpu_picture::row_length(shape, number),
    });
    Ok(CpuPicture {
        shape,
        planes: planes.collect(),
    })
}

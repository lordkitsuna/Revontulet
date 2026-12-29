//! VP9 with `rusty_vp9`.

use rusty_vp9::DecodedFrame;
use rusty_vp9::Error;
use rusty_vp9::Vp9Decoder as Decoder;

use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture;
use super::cpu_picture::CpuPicture;
use super::cpu_picture::CpuPlane;
use super::cpu_picture::Samples;

pub(crate) struct Vp9Decoder {
    decoder: Decoder,
}

impl Vp9Decoder {
    pub(crate) fn new() -> Self {
        Self {
            decoder: Decoder::new(),
        }
    }
}

impl CpuDecoder for Vp9Decoder {
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        let CodedPacket { number, data, .. } = packet;
        self.decoder
            .push(data, None)
            .map_err(|error| error.to_string())?;
        // All of the packet is decoded here, so what comes out is its own.
        let mut shown = None;
        loop {
            match self.decoder.next_frame() {
                Ok(frame) => shown = Some(frame),
                Err(Error::Again | Error::Eof) => break,
                Err(error) => return Err(error.to_string()),
            }
        }
        if let (Some(frame), Some(number)) = (shown, number) {
            ready.push(ReadyPicture {
                number,
                picture: to_picture(frame)?,
            });
        }
        Ok(())
    }
}

fn to_picture(frame: DecodedFrame) -> Result<CpuPicture, String> {
    let sample = cpu_picture::sample_format(frame.bit_depth)?;
    let layout = cpu_picture::layout(frame.subsampling_x == 1, frame.subsampling_y == 1)?;
    let is_wide = frame.bit_depth > 8;
    let planes = frame.planes.into_iter().zip(frame.strides);
    let planes = planes.map(|(samples, stride)| {
        if is_wide {
            CpuPlane {
                samples: Samples::BytePairs(samples),
                stride: stride / 2,
            }
        } else {
            CpuPlane {
                samples: Samples::Bytes(samples),
                stride,
            }
        }
    });
    Ok(CpuPicture {
        shape: cpu_picture::shape(sample, layout, frame.width, frame.height),
        planes: planes.collect(),
    })
}

//! VP8 with `vp8-decoder`.

use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_vulkan::MAX_PIXELS;
use vp8_decoder::Decoder;

use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture;
use super::cpu_picture::CpuPicture;
use super::cpu_picture::CpuPlane;
use super::cpu_picture::Samples;

pub(crate) struct Vp8Decoder {
    decoder: Decoder,
}

impl Vp8Decoder {
    pub(crate) fn new() -> Self {
        let mut decoder = Decoder::new();
        decoder.set_max_pixels(MAX_PIXELS);
        Self { decoder }
    }
}

impl CpuDecoder for Vp8Decoder {
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        let CodedPacket { number, data, .. } = packet;
        let picture = self
            .decoder
            .decode(data)
            .map_err(|error| error.to_string())?;
        if let (Some(picture), Some(number)) = (picture, number) {
            let plane = |samples: &[u8], stride| CpuPlane {
                samples: Samples::Bytes(samples.to_vec()),
                stride,
            };
            ready.push(ReadyPicture {
                number,
                picture: CpuPicture {
                    shape: cpu_picture::shape(
                        SampleFormat::U8,
                        PlaneLayout::Yuv420,
                        picture.width,
                        picture.height,
                    ),
                    planes: vec![
                        plane(picture.y, picture.y_stride),
                        plane(picture.u, picture.uv_stride),
                        plane(picture.v, picture.uv_stride),
                    ],
                },
            });
        }
        Ok(())
    }
}

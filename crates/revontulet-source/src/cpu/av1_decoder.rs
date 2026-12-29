//! AV1 with `heifer-av1-dec`, which adds film grain.

use heifer_av1_dec::Decoder;
use heifer_av1_dec::FrameParser;
use heifer_av1_dec::NativePicture;
use heifer_av1_dec::SamplePlanes;
use revontulet_api::PlaneLayout;

use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture;
use super::cpu_picture::CpuPicture;
use super::cpu_picture::CpuPlane;
use super::cpu_picture::Samples;
use crate::FilmGrain;

pub(crate) struct Av1Decoder {
    parser: FrameParser,
    decoder: Decoder,
    film_grain: FilmGrain,
}

impl Av1Decoder {
    pub(crate) fn try_new(
        header: &[u8],
        film_grain: FilmGrain,
        threads: usize,
    ) -> Result<Self, String> {
        Ok(Self {
            parser: FrameParser::from_config(header).map_err(|error| error.to_string())?,
            decoder: Decoder::new().with_threads(threads),
            film_grain,
        })
    }
}

impl CpuDecoder for Av1Decoder {
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        let CodedPacket { number, data, .. } = packet;
        let mut frames = self.parser.parse(data).map_err(|error| error.to_string())?;
        let mut shown: Option<NativePicture> = None;
        let mut layer = 0;
        for frame in &mut frames {
            if self.film_grain == FilmGrain::Remove {
                frame.header.film_grain = None;
            }
            let picture = self
                .decoder
                .decode_native(frame)
                .map_err(|error| error.to_string())?;
            if let Some(picture) = picture {
                // Of several layers, the last one is the best.
                if shown.is_some() && frame.spatial_id <= layer {
                    return Err("a packet shows several frames".to_owned());
                }
                layer = frame.spatial_id;
                shown = Some(picture);
            }
        }
        if let (Some(picture), Some(number)) = (shown, number) {
            ready.push(ReadyPicture {
                number,
                picture: to_picture(picture)?,
            });
        }
        Ok(())
    }
}

fn to_picture(picture: NativePicture) -> Result<CpuPicture, String> {
    let planes: Vec<Samples> = match picture.planes {
        SamplePlanes::U8(planes) => planes.into_iter().map(Samples::Bytes).collect(),
        SamplePlanes::U16(planes) => planes.into_iter().map(Samples::Words).collect(),
    };
    let layout = if planes.len() == 1 {
        PlaneLayout::Grey
    } else {
        cpu_picture::layout(picture.subsampling_x, picture.subsampling_y)?
    };
    let sample = cpu_picture::sample_format(picture.bit_depth)?;
    let shape = cpu_picture::shape(sample, layout, picture.width, picture.height);
    let planes = planes.into_iter().take(layout.plane_count()).enumerate();
    let planes = planes.map(|(number, samples)| CpuPlane {
        samples,
        stride: cpu_picture::row_length(shape, number),
    });
    Ok(CpuPicture {
        shape,
        planes: planes.collect(),
    })
}

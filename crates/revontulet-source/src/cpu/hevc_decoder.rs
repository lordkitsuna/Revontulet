//! HEVC with `heifer-hevc-dec`.

use heifer_hevc_dec::DecodeOptions;
use heifer_hevc_dec::Frame;
use heifer_hevc_dec::SequenceDecoder;
use revontulet_api::PlaneLayout;

use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture;
use super::cpu_picture::CpuPicture;
use super::cpu_picture::CpuPlane;
use super::cpu_picture::Samples;

/// Pictures come out in the order they are coded.
pub(crate) struct HevcDecoder {
    decoder: SequenceDecoder,
}

impl HevcDecoder {
    pub(crate) fn try_new(header: &[u8], threads: usize) -> Result<Self, String> {
        let options = DecodeOptions::new().with_max_threads(threads);
        let mut decoder = SequenceDecoder::new(options);
        decoder
            .add_parameter_sets(header)
            .map_err(|error| error.to_string())?;
        Ok(Self { decoder })
    }
}

impl CpuDecoder for HevcDecoder {
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        let CodedPacket { number, data, .. } = packet;
        // `None` for pictures that lead the keyframe decoding started at.
        let frame = self
            .decoder
            .decode_or_skip(data)
            .map_err(|error| error.to_string())?;
        if let (Some(frame), Some(number)) = (frame, number) {
            ready.push(ReadyPicture {
                number,
                picture: to_picture(frame)?,
            });
        }
        Ok(())
    }
}

fn to_picture(frame: Frame) -> Result<CpuPicture, String> {
    let layout = match frame.chroma_format {
        0 => PlaneLayout::Grey,
        1 => PlaneLayout::Yuv420,
        2 => PlaneLayout::Yuv422,
        _ => PlaneLayout::Yuv444,
    };
    let [luma, chroma] = frame.bit_depth;
    if luma != chroma && layout != PlaneLayout::Grey {
        return Err(format!("it has {luma} and {chroma} bits"));
    }
    let sample = cpu_picture::sample_format(luma)?;
    let shape = cpu_picture::shape(sample, layout, frame.widths[0], frame.heights[0]);
    let planes = frame.planes.into_iter().take(layout.plane_count());
    let planes = planes.enumerate().map(|(number, samples)| CpuPlane {
        samples: Samples::Words(samples),
        stride: cpu_picture::row_length(shape, number),
    });
    Ok(CpuPicture {
        shape,
        planes: planes.collect(),
    })
}

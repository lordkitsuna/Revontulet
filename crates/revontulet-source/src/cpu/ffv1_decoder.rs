//! FFV1 version 3 with `oxideav-ffv1`.

use oxideav_ffv1::ColorspaceType;
use oxideav_ffv1::DecodeOptions;
use oxideav_ffv1::DecodedFrame;
use oxideav_ffv1::Ffv1DecodeSession;
use oxideav_ffv1::Ffv1Version;
use oxideav_ffv1::FramePixelDimensions;
use oxideav_ffv1::PictureStructure;
use revontulet_api::FieldOrder;
use revontulet_api::PlaneLayout;
use revontulet_demux::VideoTrack;
use revontulet_vulkan::MAX_PIXELS;

use super::cpu_decoder::CodedPacket;
use super::cpu_decoder::CpuDecoder;
use super::cpu_decoder::ReadyPicture;
use super::cpu_picture;
use super::cpu_picture::CpuPicture;
use super::cpu_picture::CpuPlane;
use super::cpu_picture::Samples;

pub(crate) struct Ffv1Decoder {
    session: Ffv1DecodeSession,
    layout: PlaneLayout,
    field_order: FieldOrder,
}

impl Ffv1Decoder {
    pub(crate) fn try_new(track: &VideoTrack, threads: usize) -> Result<Self, String> {
        if track.setup.is_empty() {
            return Err("it is FFV1 before version 3".to_owned());
        }
        let parameters = oxideav_ffv1::parse_quantization_table_sets(&track.setup)
            .map_err(|error| error.to_string())?;
        let record = parameters.record;
        if record.version != Ffv1Version::V3 {
            return Err("it is FFV1 before version 3".to_owned());
        }
        if record.colorspace_type != ColorspaceType::YCbCr {
            // Not compared with FFmpeg yet.
            return Err("it is RGB".to_owned());
        }
        if record.extra_plane {
            return Err("it has transparency".to_owned());
        }
        let layout = if record.chroma_planes {
            match (
                record.log2_h_chroma_subsample,
                record.log2_v_chroma_subsample,
            ) {
                (wide @ (0 | 1), high @ (0 | 1)) => cpu_picture::layout(wide == 1, high == 1)?,
                _ => return Err("its chroma is smaller than half".to_owned()),
            }
        } else {
            PlaneLayout::Grey
        };
        let size = track.stated_size.ok_or("the file states no picture size")?;
        if u64::from(size.width) * u64::from(size.height) > MAX_PIXELS {
            return Err(format!("its pictures are {}x{}", size.width, size.height));
        }
        let dimensions = FramePixelDimensions::new(size.width, size.height)
            .map_err(|error| error.to_string())?;
        let has_checksums = record.ec.is_some_and(|ec| ec != 0);
        // Strict: a slice whose checksum is wrong is an error.
        let options = DecodeOptions::strict().with_threads(threads);
        Ok(Self {
            session: Ffv1DecodeSession::with_options(
                record,
                parameters.quant_table_sets,
                dimensions,
                has_checksums,
                options,
            ),
            layout,
            field_order: FieldOrder::Unspecified,
        })
    }

    fn to_picture(&self, frame: DecodedFrame) -> Result<CpuPicture, String> {
        let sample = cpu_picture::sample_format(frame.bits_per_raw_sample)?;
        let shape = cpu_picture::shape(sample, self.layout, frame.width, frame.height);
        let planes = frame.planes.into_iter().take(self.layout.plane_count());
        let planes = planes.enumerate().map(|(number, plane)| CpuPlane {
            samples: Samples::Integers(plane.samples),
            stride: cpu_picture::row_length(shape, number),
        });
        Ok(CpuPicture {
            shape,
            planes: planes.collect(),
        })
    }
}

impl CpuDecoder for Ffv1Decoder {
    fn decode(
        &mut self,
        packet: CodedPacket<'_>,
        ready: &mut Vec<ReadyPicture>,
    ) -> Result<(), String> {
        let CodedPacket { number, data, .. } = packet;
        let frame = self
            .session
            .decode_next_frame(data)
            .map_err(|error| error.to_string())?;
        let structure = frame
            .slice_headers
            .first()
            .map(|header| header.picture_structure);
        self.field_order = match structure {
            Some(PictureStructure::TopFieldFirst) => FieldOrder::TopFirst,
            Some(PictureStructure::BottomFieldFirst) => FieldOrder::BottomFirst,
            Some(PictureStructure::Progressive) => FieldOrder::Progressive,
            Some(PictureStructure::Unknown) | None => FieldOrder::Unspecified,
        };
        if let Some(number) = number {
            ready.push(ReadyPicture {
                number,
                picture: self.to_picture(frame)?,
            });
        }
        Ok(())
    }

    fn field_order(&self) -> FieldOrder {
        self.field_order
    }
}

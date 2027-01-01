//! `PictureInfo`: what a video says about one of its pictures, in the same
//! terms for every codec.

use cros_codecs::codec::av1::parser::ChromaSamplePosition;
use cros_codecs::codec::av1::parser::SequenceHeaderObu;
use cros_codecs::codec::h264;
use cros_codecs::codec::h264::parser::Rect;
use cros_codecs::codec::h265;

use crate::hdr_metadata::HdrMetadata;
use crate::nv12_frame::VisibleRect;
use crate::vp9::FrameHeader;

/// H.273's code for "unspecified".
const UNSPECIFIED: u8 = 2;

/// What a video says about one of its pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PictureInfo {
    /// The part of the decoded picture to show.
    pub visible: VisibleRect,
    /// 8 to 14. The Vulkan decoders take 8 and 10.
    pub bit_depth: u8,
    /// The width and height of one pixel, in any unit, if the video says so.
    pub pixel_aspect: Option<(u32, u32)>,
    pub colour: StreamColour,
    pub hdr: HdrMetadata,
    pub frame_rate: Option<FrameRate>,
    /// The sequence allows film grain. Only AV1 says so here.
    pub allows_film_grain: bool,
}

/// The sizes of one pixel that `aspect_ratio_idc` counts from 1 on: table E-1 of H.264 and H.265.
const PIXEL_ASPECTS: [(u32, u32); 16] = [
    (1, 1),
    (12, 11),
    (10, 11),
    (16, 11),
    (40, 33),
    (24, 11),
    (20, 11),
    (32, 11),
    (80, 33),
    (18, 11),
    (15, 11),
    (64, 33),
    (160, 99),
    (4, 3),
    (3, 2),
    (2, 1),
];

/// `stated` counts if `code` is 255, and other codes outside of the table mean nothing.
fn pixel_aspect(is_present: bool, code: u32, stated: (u32, u32)) -> Option<(u32, u32)> {
    let found = match code {
        255 => Some(stated),
        _ => {
            let place = usize::try_from(code).ok()?.checked_sub(1)?;
            PIXEL_ASPECTS.get(place).copied()
        }
    };
    found.filter(|(width, height)| is_present && *width > 0 && *height > 0)
}

/// Frames per second, not reduced.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRate {
    pub numerator: u64,
    pub denominator: u64,
}

/// The colour a video states, in the code points of ITU-T H.273. `None` is
/// what it leaves to the container. What counts as leaving out differs between
/// codecs, and follows FFmpeg.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamColour {
    pub primaries: Option<u8>,
    pub transfer: Option<u8>,
    pub matrix: Option<u8>,
    pub is_full_range: Option<bool>,
    /// `chroma_sample_loc_type`.
    pub chroma_location: Option<u8>,
}

impl PictureInfo {
    pub(crate) fn from_h264(sps: &h264::parser::Sps, hdr: HdrMetadata) -> Self {
        let vui = &sps.vui_parameters;
        let has_vui = sps.vui_parameters_present_flag;
        let has_signal = has_vui && vui.video_signal_type_present_flag;
        let code = |value: u8| (has_signal && vui.colour_description_present_flag).then_some(value);
        Self {
            visible: visible(&sps.visible_rectangle()),
            bit_depth: sps.bit_depth_luma_minus8 + 8,
            pixel_aspect: pixel_aspect(
                has_vui && vui.aspect_ratio_info_present_flag,
                vui.aspect_ratio_idc.into(),
                (vui.sar_width.into(), vui.sar_height.into()),
            ),
            colour: StreamColour {
                primaries: code(vui.colour_primaries),
                transfer: code(vui.transfer_characteristics),
                matrix: code(vui.matrix_coefficients),
                is_full_range: has_signal.then_some(vui.video_full_range_flag),
                // E.2.1: 0 if it is left out.
                chroma_location: Some(if has_vui && vui.chroma_loc_info_present_flag {
                    vui.chroma_sample_loc_type_top_field
                } else {
                    0
                }),
            },
            hdr,
            // A tick is one field.
            frame_rate: rate(
                has_vui && vui.timing_info_present_flag,
                vui.time_scale,
                2 * u64::from(vui.num_units_in_tick),
            ),
            allows_film_grain: false,
        }
    }

    pub(crate) fn from_hevc(sps: &h265::parser::Sps, hdr: HdrMetadata) -> Self {
        let vui = &sps.vui_parameters;
        let has_vui = sps.vui_parameters_present_flag;
        let has_signal = has_vui && vui.video_signal_type_present_flag;
        let code = |value: u32| {
            let is_present = has_signal && vui.colour_description_present_flag;
            // E.3.1: what is left out is unspecified, whatever the container
            // says.
            let code = u8::try_from(value).ok().filter(|_| is_present);
            Some(code.unwrap_or(UNSPECIFIED))
        };
        Self {
            visible: visible(&sps.visible_rectangle()),
            bit_depth: sps.bit_depth_luma_minus8 + 8,
            pixel_aspect: pixel_aspect(
                has_vui && vui.aspect_ratio_info_present_flag,
                vui.aspect_ratio_idc,
                (vui.sar_width, vui.sar_height),
            ),
            colour: StreamColour {
                primaries: code(vui.colour_primaries),
                transfer: code(vui.transfer_characteristics),
                matrix: code(vui.matrix_coeffs),
                is_full_range: Some(has_signal && vui.video_full_range_flag),
                // Only 4:2:0 has one.
                chroma_location: (sps.chroma_format_idc == 1).then(|| {
                    u8::try_from(vui.chroma_sample_loc_type_top_field)
                        .ok()
                        .filter(|_| has_vui && vui.chroma_loc_info_present_flag)
                        .unwrap_or(0)
                }),
            },
            hdr,
            frame_rate: rate(
                has_vui && vui.timing_info_present_flag,
                vui.time_scale,
                vui.num_units_in_tick.into(),
            ),
            allows_film_grain: false,
        }
    }

    pub(crate) fn from_av1(sequence: &SequenceHeaderObu, hdr: HdrMetadata) -> Self {
        let config = &sequence.color_config;
        let code = |value: u32| {
            let is_present = config.color_description_present_flag;
            u8::try_from(value).ok().filter(|_| is_present)
        };
        let timing = &sequence.timing_info;
        Self {
            visible: VisibleRect {
                left: 0,
                top: 0,
                width: u32::from(sequence.max_frame_width_minus_1) + 1,
                height: u32::from(sequence.max_frame_height_minus_1) + 1,
            },
            bit_depth: match (config.high_bitdepth, config.twelve_bit) {
                (false, _) => 8,
                (true, false) => 10,
                (true, true) => 12,
            },
            pixel_aspect: None,
            colour: StreamColour {
                primaries: code(config.color_primaries as u32),
                transfer: code(config.transfer_characteristics as u32),
                matrix: code(config.matrix_coefficients as u32),
                is_full_range: Some(config.color_range),
                chroma_location: match config.chroma_sample_position {
                    ChromaSamplePosition::Vertical => Some(0),
                    ChromaSamplePosition::Colocated => Some(2),
                    _ => None,
                },
            },
            hdr,
            frame_rate: rate(
                sequence.timing_info_present_flag && timing.equal_picture_interval,
                timing.time_scale,
                u64::from(timing.num_units_in_display_tick)
                    * (u64::from(timing.num_ticks_per_picture_minus_1) + 1),
            ),
            allows_film_grain: sequence.film_grain_params_present,
        }
    }

    pub(crate) fn from_vp9(header: &FrameHeader) -> Self {
        // VP9 names common combinations. FFmpeg reads them the same way.
        let matrix = match header.colour.colour_space {
            1 => 5,
            2 => 1,
            3 => 6,
            4 => 7,
            5 => 9,
            // RGB, stored as green, blue and red.
            7 => 0,
            _ => UNSPECIFIED,
        };
        Self {
            visible: VisibleRect {
                left: 0,
                top: 0,
                width: header.width,
                height: header.height,
            },
            bit_depth: header.colour.bit_depth,
            pixel_aspect: None,
            colour: StreamColour {
                primaries: None,
                transfer: None,
                matrix: Some(matrix),
                is_full_range: Some(header.colour.full_range),
                chroma_location: None,
            },
            hdr: HdrMetadata::default(),
            frame_rate: None,
            allows_film_grain: false,
        }
    }
}

/// `max` holds the size, not the lower right corner (see `FOXDEN.md` of our
/// copy of cros-codecs).
fn visible(rectangle: &Rect<u32>) -> VisibleRect {
    VisibleRect {
        left: rectangle.min.x,
        top: rectangle.min.y,
        width: rectangle.max.x,
        height: rectangle.max.y,
    }
}

fn rate(is_present: bool, units_in_second: u32, units_in_frame: u64) -> Option<FrameRate> {
    (is_present && units_in_second > 0 && units_in_frame > 0).then_some(FrameRate {
        numerator: units_in_second.into(),
        denominator: units_in_frame,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_for_the_shape_of_pixels() {
        for (code, expected) in [
            (0, None),
            (1, Some((1, 1))),
            (4, Some((16, 11))),
            (16, Some((2, 1))),
            (17, None),
            (254, None),
            (255, Some((32, 27))),
        ] {
            assert_eq!(pixel_aspect(true, code, (32, 27)), expected, "{code}");
            assert_eq!(pixel_aspect(false, code, (32, 27)), None, "{code} left out");
        }
        for stated in [(0, 1), (1, 0)] {
            assert_eq!(pixel_aspect(true, 255, stated), None, "{stated:?}");
        }
    }
}

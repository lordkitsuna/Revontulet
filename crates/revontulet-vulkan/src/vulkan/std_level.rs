//! The Vulkan Video std headers number levels by position; these find a
//! stream's level there.

use vulkanalia::vk::video;

#[rustfmt::skip]
/// H.264 levels in `StdVideoH264LevelIdc` order.
const H264: [(u8, u8); 19] = [
    (1, 0), (1, 1), (1, 2), (1, 3), (2, 0), (2, 1), (2, 2), (3, 0), (3, 1), (3, 2),
    (4, 0), (4, 1), (4, 2), (5, 0), (5, 1), (5, 2), (6, 0), (6, 1), (6, 2),
];

#[rustfmt::skip]
/// HEVC levels in `StdVideoH265LevelIdc` order.
const HEVC: [(u8, u8); 13] = [
    (1, 0), (2, 0), (2, 1), (3, 0), (3, 1), (4, 0), (4, 1), (5, 0), (5, 1), (5, 2),
    (6, 0), (6, 1), (6, 2),
];

/// The std level for an SPS's `level_idc` (ten times the level; 9 is
/// level 1b, which the std headers number as 1.1).
pub(crate) fn h264_idc(level_idc: u8) -> video::StdVideoH264LevelIdc {
    let wanted = if level_idc == 9 {
        (1, 1)
    } else {
        (level_idc / 10, level_idc % 10)
    };
    let position = H264.iter().position(|&level| level == wanted);
    // An unknown level asks for the highest; the parser accepts only the
    // levels in the table.
    let position = position.unwrap_or(H264.len() - 1);
    video::StdVideoH264LevelIdc(i32::try_from(position).unwrap_or(0))
}

/// The std level for a profile-tier-level's `general_level_idc` (thirty
/// times the level).
pub(crate) fn hevc_idc(level_idc: u8) -> video::StdVideoH265LevelIdc {
    let wanted = (level_idc / 30, level_idc % 30 / 3);
    let position = HEVC.iter().position(|&level| level == wanted);
    // An unknown level asks for the highest; the parser accepts only the
    // levels in the table.
    let position = position.unwrap_or(HEVC.len() - 1);
    video::StdVideoH265LevelIdc(i32::try_from(position).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_follow_the_std_header_order() {
        assert_eq!(h264_idc(51), video::STD_VIDEO_H264_LEVEL_IDC_5_1);
        assert_eq!(h264_idc(62), video::STD_VIDEO_H264_LEVEL_IDC_6_2);
        assert_eq!(h264_idc(9), video::STD_VIDEO_H264_LEVEL_IDC_1_1, "1b");
        assert_eq!(hevc_idc(123), video::STD_VIDEO_H265_LEVEL_IDC_4_1);
        assert_eq!(hevc_idc(186), video::STD_VIDEO_H265_LEVEL_IDC_6_2);
    }
}

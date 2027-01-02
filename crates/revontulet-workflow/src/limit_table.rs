//! Which numbers the settings of each step take. A test tries them with the filters.

use crate::limits::Limits;
use crate::limits::Limits::Above;
use crate::limits::Limits::AtLeast;
use crate::limits::Limits::Between;
use crate::limits::Limits::MoreThan;
use crate::limits::Limits::OneOf;
use crate::limits::Limits::Words;

/// By the names of the step and its setting.
pub(crate) const LIMITS: &[(&str, &[(&str, Limits)])] = &[
    (
        "add_borders",
        &[
            ("bottom", Words("0 or more, and even for 4:2:0 video")),
            ("left", Words("0 or more, and even for 4:2:0 video")),
            ("right", Words("0 or more, and even for 4:2:0 video")),
            ("top", Words("0 or more, and even for 4:2:0 video")),
        ],
    ),
    (
        "add_grain",
        &[
            ("chroma_strength", Between(0.0, 128.0)),
            ("horizontal_correlation", Between(0.0, 0.9)),
            ("luma_scaling", Between(0.0, 1000.0)),
            ("seed", Between(0.0, 4294967295.0)),
            ("strength", Between(0.0, 128.0)),
            ("vertical_correlation", Between(0.0, 0.9)),
        ],
    ),
    (
        "area_mask",
        &[
            ("columns", Words("from 0 to the width of the picture")),
            ("rows", Words("from 0 to the height of the picture")),
            ("softness", Between(0.0, 1000.0)),
        ],
    ),
    (
        "average_frames",
        &[(
            "weights",
            Words("an odd quantity of them, 13 at most, whose sum is not 0"),
        )],
    ),
    (
        "based_aa",
        &[
            (
                "directions_connects",
                Words("from 0 to 1, and not more than 1 together with `directions_steepens`"),
            ),
            ("directions_most_reach", Between(1.0, 40.0)),
            ("directions_radius", Between(0.0, 3.0)),
            (
                "directions_steepens",
                Words("from 0 to 1, and not more than 1 together with `directions_connects`"),
            ),
            ("directions_straightens", Between(0.0, 10000.0)),
            ("edge_strength", Between(0.0, 255.0)),
            ("enlargement", Between(1.0, 4.0)),
            ("scaling", Between(0.0, 1.0)),
        ],
    ),
    (
        "bilateral",
        &[
            ("contrast", Between(0.1, 255.0)),
            ("spatial", Between(0.1, 6.0)),
        ],
    ),
    (
        "blur",
        &[
            (
                "across",
                Words(
                    "`gaussian:0` to `gaussian:64`, `mean:0` to `mean:256` or `binomial:0` to `binomial:256`",
                ),
            ),
            (
                "down",
                Words(
                    "`gaussian:0` to `gaussian:64`, `mean:0` to `mean:256` or `binomial:0` to `binomial:256`",
                ),
            ),
        ],
    ),
    (
        "bm3d",
        &[
            ("block_step", Between(1.0, 8.0)),
            ("followed", Between(1.0, 8.0)),
            ("followed_radius", Between(1.0, 8.0)),
            ("frames", Between(0.0, 4.0)),
            ("radius", Between(1.0, 16.0)),
            ("sigma", Between(0.0, 1000.0)),
        ],
    ),
    ("bright_text_mask", &[("threshold", Between(0.0, 255.0))]),
    (
        "canny",
        &[
            ("edges_blur", Between(0.0, 20.0)),
            ("edges_scale", Above(0.0, 1000.0)),
            ("high", Words("`low` or more")),
            ("low", Words("above 0 and up to `high`")),
        ],
    ),
    (
        "clahe",
        &[
            ("columns", Words("from 1 to 16, or less for small pictures")),
            ("limit", Between(1.0, 256.0)),
            ("rows", Words("from 1 to 16, or less for small pictures")),
        ],
    ),
    (
        "comb_mask",
        &[
            ("motion", Between(0.0, 255.0)),
            ("threshold", Between(0.0, 255.0)),
            (
                "white_from",
                Words("more than `threshold`, and only with `metric=product`"),
            ),
        ],
    ),
    (
        "combed_frames",
        &[
            (
                "block_height",
                Words("4, 8, 16, 32, 64, 128, 256, 512, 1024 or 2048"),
            ),
            (
                "block_width",
                Words("4, 8, 16, 32, 64, 128, 256, 512, 1024 or 2048"),
            ),
            (
                "most_combed",
                Words("from 0 to the number of pixels in a block minus 1"),
            ),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "compensate",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("most_difference", Between(0.0, 16384.0)),
            ("offset", Words("from -6 to 6, but not 0")),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    (
        "compensate_camera",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("offset", Words("from -6 to 6, but not 0")),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("share", Between(0.0, 1.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    (
        "compress_blocks",
        &[(
            "codec",
            Words(
                "`mpeg2:1` to `mpeg2:31`, `mpeg2:1:8` to `mpeg2:31:11` or `jpeg:1` to `jpeg:100`",
            ),
        )],
    ),
    ("contrasharpen", &[("radius", Between(1.0, 3.0))]),
    (
        "contrasharpen_dehaloed",
        &[("sharpness", Between(0.0, 10.0))],
    ),
    (
        "contrast_adaptive_sharpen",
        &[("sharpness", Between(0.0, 1.0))],
    ),
    (
        "crop",
        &[
            ("bottom", Words("0 or more, and even for 4:2:0 video")),
            ("left", Words("0 or more, and even for 4:2:0 video")),
            ("right", Words("0 or more, and even for 4:2:0 video")),
            ("top", Words("0 or more, and even for 4:2:0 video")),
        ],
    ),
    (
        "crossfade",
        &[(
            "frames",
            Words("from 0 to the number of frames in the shorter clip"),
        )],
    ),
    ("dark_edge_mask", &[("blur", Between(0.0, 20.0))]),
    (
        "darken_lines",
        &[
            ("brightest", Between(0.0, 255.0)),
            ("most_contrast", Between(0.0, 255.0)),
            ("strength", Between(0.0, 10.0)),
            ("thinning", Between(0.0, 10.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    ("dct_filter", &[("factors", Between(0.0, 1.0))]),
    (
        "deband",
        &[
            ("chroma_threshold", Between(0.0, 128.0)),
            ("detail_most_bend", Between(0.01, 100.0)),
            ("detail_most_difference", Between(0.01, 100.0)),
            ("detail_slopes", Words("`0:0` to `100:90`")),
            ("radius", Between(1.0, 255.0)),
            ("seed", Between(0.0, 4294967295.0)),
            ("threshold", Between(0.0, 128.0)),
        ],
    ),
    (
        "deblock",
        &[
            ("alpha_offset", Between(-128.0, 127.0)),
            ("beta_offset", Between(-128.0, 127.0)),
            ("strength", Between(0.0, 60.0)),
        ],
    ),
    (
        "deblock_qed",
        &[
            ("borders_alpha_offset", Between(-128.0, 127.0)),
            ("borders_beta_offset", Between(-128.0, 127.0)),
            ("borders_strength", Between(0.0, 60.0)),
            ("insides_alpha_offset", Between(-128.0, 127.0)),
            ("insides_beta_offset", Between(-128.0, 127.0)),
            ("insides_strength", Between(0.0, 60.0)),
        ],
    ),
    (
        "decimate",
        &[
            (
                "block_height",
                OneOf(&[4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0]),
            ),
            (
                "block_width",
                OneOf(&[4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0, 512.0]),
            ),
            ("cycle", Between(2.0, 25.0)),
            ("duplicate_percent", Between(0.0, 100.0)),
            ("scene_percent", Between(0.0, 100.0)),
        ],
    ),
    (
        "degrain",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("frames", Between(1.0, 6.0)),
            ("most_change", Between(0.0, 255.0)),
            ("most_difference", Between(0.0, 16384.0)),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("shares", Between(0.0, 100.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    (
        "degrain_from",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("frames", Between(1.0, 6.0)),
            ("most_change", Between(0.0, 255.0)),
            ("most_difference", Between(0.0, 16384.0)),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("shares", Between(0.0, 100.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    (
        "degrain_median",
        &[
            ("chroma_most_change", Between(0.0, 255.0)),
            ("mode", Between(0.0, 5.0)),
            ("most_change", Between(0.0, 255.0)),
        ],
    ),
    (
        "dehalo_alpha",
        &[
            ("blur", Between(0.01, 16.0)),
            ("bright", Between(0.0, 1.0)),
            ("dark", Between(0.0, 1.0)),
            ("enlargement", Between(1.0, 4.0)),
            ("high_sensitivity", Between(0.0, 100.0)),
            ("low_sensitivity", Between(0.0, 100.0)),
        ],
    ),
    (
        "dering",
        &[
            ("brighter", Between(0.0, 255.0)),
            ("darker", Between(0.0, 255.0)),
            ("edge_strength", Between(0.0, 255.0)),
            ("radius", Between(1.0, 16.0)),
            ("sharpness", Between(0.0, 10.0)),
        ],
    ),
    (
        "descale",
        &[
            (
                "area",
                Words(
                    "`left:top:width:height`, for example `0.5:0:1280:720`, where the width and the height are from half of the new size to the size of the clip",
                ),
            ),
            ("height", Words("from 1 to the height of the clip")),
            ("width", Words("from 1 to the width of the clip")),
        ],
    ),
    (
        "descale_mask",
        &[
            ("height", Between(1.0, 65536.0)),
            ("threshold", Above(0.0, 255.0)),
            ("width", Between(1.0, 65536.0)),
        ],
    ),
    (
        "detail_mask",
        &[
            ("blur", Between(0.0, 64.0)),
            ("contrast", Between(0.0, 255.0)),
            ("edge_strength", AtLeast(0.0)),
            ("radius", Between(1.0, 64.0)),
        ],
    ),
    (
        "dfttest",
        &[
            (
                "block_size",
                Words("from 2 to 64, and larger than `overlap`"),
            ),
            ("frames", Between(0.0, 6.0)),
            (
                "overlap",
                Words(
                    "from 0 to half of `block_size`, or more if `block_size` minus `overlap` divides `block_size`",
                ),
            ),
            (
                "rule",
                Words(
                    "`wiener:0.01` to `wiener:10`, `threshold`, `multiply`, `multiply_range:10:500:1` or `enhance:10:500`, where other numbers are from 0 to 1000000000",
                ),
            ),
            (
                "sigma",
                Words(
                    "`0` to `1000000000`, or a list that starts at 0 and ends at 1, for example `0:2,0.5:8,1:12`",
                ),
            ),
        ],
    ),
    ("dpir", &[("strength", Between(0.0, 100.0))]),
    ("edge_cleaner", &[("depth", Between(1.0, 64.0))]),
    (
        "edge_mask",
        &[("blur", Between(0.0, 20.0)), ("scale", Above(0.0, 1000.0))],
    ),
    (
        "eedi2",
        &[
            ("dilate_from", Between(0.0, 255.0)),
            ("erode_below", Between(0.0, 255.0)),
            ("line_contrast", Between(0.0, 1020.0)),
            ("most_reach", Between(1.0, 29.0)),
            ("steepness", Between(0.0, 510.0)),
            ("tolerance", Between(0.0, 256.0)),
            ("variance", Between(0.0, 20000.0)),
        ],
    ),
    (
        "eedi3",
        &[
            ("check_change", MoreThan(0.0)),
            ("check_difference", MoreThan(0.0)),
            ("check_reach", MoreThan(0.0)),
            (
                "connects",
                Words("from 0 to 1, and not more than 1 together with `steepens`"),
            ),
            ("most_reach", Between(1.0, 40.0)),
            ("radius", Between(0.0, 3.0)),
            (
                "steepens",
                Words("from 0 to 1, and not more than 1 together with `connects`"),
            ),
            ("straightens", Between(0.0, 10000.0)),
        ],
    ),
    ("enlarge", &[("times", OneOf(&[2.0, 4.0, 8.0]))]),
    ("even_out_fades", &[("colour", Between(0.0, 255.0))]),
    (
        "fading_subtitle_mask",
        &[("growth", Between(0.0, 64.0)), ("least", Above(0.0, 255.0))],
    ),
    ("ffdnet", &[("strength", Between(0.0, 100.0))]),
    (
        "film_grain",
        &[
            ("blur", Between(0.3, 3.0)),
            ("radius", Between(0.05, 2.0)),
            ("seed", Between(0.0, 4294967295.0)),
        ],
    ),
    (
        "fine_dehalo",
        &[
            ("all_edges", Between(0.0, 1000.0)),
            ("alpha_blur", Between(0.01, 16.0)),
            ("alpha_bright", Between(0.0, 1.0)),
            ("alpha_dark", Between(0.0, 1.0)),
            ("alpha_enlargement", Between(1.0, 4.0)),
            ("alpha_high_sensitivity", Between(0.0, 100.0)),
            ("alpha_low_sensitivity", Between(0.0, 100.0)),
            ("radius", Between(1.0, 16.0)),
            ("strong_edges", Between(0.0, 1000.0)),
        ],
    ),
    (
        "fine_dehalo2",
        &[
            ("bright", Between(0.0, 1.0)),
            ("dark", Between(0.0, 1.0)),
            ("radius", Between(1.0, 8.0)),
        ],
    ),
    (
        "fine_sharp",
        &[
            ("edge_sharpening", Between(0.0, 1.0)),
            ("faint_damping", Between(0.0, 65025.0)),
            ("mild_damping", Between(0.0, 255.0)),
            ("neutral_detail", Between(0.001, 255.0)),
            ("softening", Between(0.0, 1.5)),
            ("strength", Between(0.0, 255.0)),
            ("unevenness", Between(1.0, 100.0)),
        ],
    ),
    (
        "fix_edge_lines",
        &[
            (
                "columns",
                Words(
                    "`0:-100` to `0:100`, where the first number is the line and the second number is the percentage",
                ),
            ),
            (
                "rows",
                Words(
                    "`0:-100` to `0:100`, where the first number is the line and the second number is the percentage",
                ),
            ),
        ],
    ),
    (
        "flux_smooth",
        &[
            ("spatial", Between(0.0, 255.0)),
            ("temporal", Between(0.0, 255.0)),
        ],
    ),
    (
        "freeze_frames",
        &[
            ("frames", Words("from `0` to the number of the last frame")),
            ("show", Words("from 0 to the number of the last frame")),
        ],
    ),
    (
        "good_resize",
        &[
            ("height", Between(1.0, 65536.0)),
            ("width", Between(1.0, 65536.0)),
        ],
    ),
    ("grain_mask", &[("luma_scaling", Between(0.0, 1000.0))]),
    ("grow", &[("radius", Between(0.0, 64.0))]),
    (
        "guided_filter",
        &[
            ("radius", Between(1.0, 255.0)),
            ("strength", Between(0.0, 255.0)),
        ],
    ),
    (
        "hdr_to_sdr",
        &[
            (
                "brightness",
                Words("`measured:0` to `measured:120` or `fixed:100` to `fixed:10000`"),
            ),
            (
                "curve",
                Words(
                    "`spline:0` to `spline:1.5`, `bt2390:0.5` to `bt2390:2`, `reinhard:0.01` to `reinhard:0.99`, `mobius:0.01` to `mobius:0.99`, `gamma:0.01` to `gamma:0.99`, `linear:0.01` to `linear:10`, `bt2446a`, `st2094_10`, `hable` or `clip`",
                ),
            ),
            ("detail_size", Between(1.0, 10.0)),
            ("detail_strength", Between(0.0, 2.0)),
        ],
    ),
    (
        "interpolate",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            (
                "rate",
                Words("`2x` to `100x`, or the new frame rate, for example `60`"),
            ),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    ("interquartile_mean", &[("radius", Between(1.0, 3.0))]),
    (
        "limit_change",
        &[
            ("brighter", Between(0.0, 255.0)),
            ("darker", Between(0.0, 255.0)),
            ("softness", Between(1.0, 65535.0)),
        ],
    ),
    ("line_mask", &[("threshold", Between(0.0, 255.0))]),
    (
        "match_fields",
        &[
            ("block_height", Words("4, 8, 16, 32, 64, 128, 256 or 512")),
            ("block_width", Words("4, 8, 16, 32, 64, 128, 256 or 512")),
            (
                "comb_limit",
                Words("from 0 to the number of pixels in a block"),
            ),
            ("comb_threshold", Between(0.0, 255.0)),
            ("ignored_rows", Words("from 0 to the height of the picture")),
            ("mode", Between(0.0, 5.0)),
            ("scene_percent", Between(0.0, 100.0)),
        ],
    ),
    (
        "match_edge_lines",
        &[
            ("bottom", Between(0.0, 32.0)),
            ("left", Between(0.0, 32.0)),
            ("most_change", Between(0.0, 255.0)),
            ("radius", Between(1.0, 1000.0)),
            ("right", Between(0.0, 32.0)),
            ("top", Between(0.0, 32.0)),
        ],
    ),
    ("median", &[("radius", Between(1.0, 7.0))]),
    (
        "motion_blur",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("shutter", Between(0.0, 2.0)),
            ("smoothness", Between(0.0, 256.0)),
            ("step", Between(0.25, 16.0)),
        ],
    ),
    (
        "motion_mask",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("gamma", Between(0.01, 100.0)),
            (
                "kind",
                Words(
                    "`length:0.001` to `length:100000`, `difference:0.001` to `difference:100000`, `covered:0.001` to `covered:100000` or `other_scene`",
                ),
            ),
            ("offset", Words("from -6 to 6, but not 0")),
            ("other_scene", Between(0.0, 1.0)),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    (
        "nl_means",
        &[
            ("chroma_strength", Between(0.0, 255.0)),
            ("frames", Between(0.0, 8.0)),
            ("patch_radius", Between(0.0, 8.0)),
            ("search_radius", Between(0.0, 16.0)),
            ("strength", Between(0.0, 255.0)),
        ],
    ),
    (
        "overlay",
        &[
            (
                "column",
                Words(
                    "even for 4:2:0 video, and a number below 0 cuts off a part of the other clip",
                ),
            ),
            ("opacity", Between(0.0, 1.0)),
            (
                "row",
                Words(
                    "even for 4:2:0 video, and a number below 0 cuts off a part of the other clip",
                ),
            ),
        ],
    ),
    ("plane", &[("plane", Between(0.0, 2.0))]),
    (
        "qtgmc",
        &[
            ("final_difference", Between(0.0, 16384.0)),
            ("final_frames", Between(0.0, 3.0)),
            ("limit_margin", Between(0.0, 255.0)),
            ("limit_radius", Between(1.0, 3.0)),
            ("noise_part_at_the_end", Words("from 0 to 2")),
            ("noise_part_before_last_mean", Between(0.0, 2.0)),
            ("sharpness", Between(0.0, 10.0)),
            ("sharpness_margin", Between(0.0, 255.0)),
            ("smooth_difference", Between(0.0, 16384.0)),
            ("smooth_frames", Between(0.0, 3.0)),
            ("thinning", Between(0.0, 1.0)),
        ],
    ),
    (
        "rebuild_frames",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("numbers", Words("from 0 to the number of the last frame")),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    (
        "remove_banding",
        &[
            ("brighter", Between(0.0, 255.0)),
            ("chroma_threshold", Between(0.0, 128.0)),
            ("darker", Between(0.0, 255.0)),
            ("radius", Between(1.0, 191.0)),
            ("seed", Between(0.0, 4294967295.0)),
            ("softness", Between(1.0, 65535.0)),
            ("threshold", Between(0.0, 128.0)),
        ],
    ),
    (
        "remove_colour_noise",
        &[
            ("frames", Between(0.0, 1.0)),
            ("scale", Between(1.0, 100.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "remove_dot_crawl",
        &[
            ("fade", Between(1.0, 255.0)),
            ("still_threshold", Between(0.0, 255.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "remove_field_leftovers",
        &[
            ("most_change_factor", Between(0.0, 255.0)),
            ("radius", Between(1.0, 3.0)),
        ],
    ),
    ("remove_grain", &[("modes", Between(0.0, 24.0))]),
    (
        "remove_frames",
        &[("frames", Words("from `0` to the number of the last frame"))],
    ),
    (
        "remove_mosquito_noise",
        &[
            ("radius", Between(1.0, 2.0)),
            ("restore", Between(0.0, 1.0)),
            ("strength", Between(0.0, 1.0)),
        ],
    ),
    (
        "remove_shimmer",
        &[
            ("final_difference", Between(0.0, 16384.0)),
            ("final_frames", Between(0.0, 3.0)),
            ("limit_margin", Between(0.0, 255.0)),
            ("limit_radius", Between(1.0, 3.0)),
            ("noise_part_at_the_end", Words("from 0 to 2")),
            ("noise_part_before_last_mean", Between(0.0, 2.0)),
            ("sharpness", Between(0.0, 10.0)),
            ("sharpness_margin", Between(0.0, 255.0)),
            ("smooth_difference", Between(0.0, 16384.0)),
            ("smooth_frames", Between(0.0, 3.0)),
            ("thinning", Between(0.0, 1.0)),
        ],
    ),
    ("repair", &[("modes", Between(0.0, 24.0))]),
    (
        "repair_deinterlaced",
        &[
            ("difference", Words("0, or from 0.001 to 16384")),
            ("qtgmc_final_difference", Between(0.0, 16384.0)),
            ("qtgmc_final_frames", Between(0.0, 3.0)),
            ("qtgmc_limit_margin", Between(0.0, 255.0)),
            ("qtgmc_limit_radius", Between(1.0, 3.0)),
            ("qtgmc_sharpness", Between(0.0, 10.0)),
            ("qtgmc_sharpness_margin", Between(0.0, 255.0)),
            ("qtgmc_smooth_difference", Between(0.0, 16384.0)),
            ("qtgmc_smooth_frames", Between(0.0, 3.0)),
            ("qtgmc_thinning", Between(0.0, 1.0)),
        ],
    ),
    (
        "replace_frames",
        &[("frames", Words("from `0` to the number of the last frame"))],
    ),
    (
        "replace_repeated",
        &[
            ("most_frames", Between(1.0, 5.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "resize",
        &[
            ("height", Between(1.0, 65536.0)),
            ("width", Between(1.0, 65536.0)),
        ],
    ),
    (
        "retinex",
        &[
            ("chroma_protect", Between(1.0, 100.0)),
            ("cut_bright", Between(0.0, 0.4)),
            ("cut_dark", Between(0.0, 0.4)),
            ("sizes", Between(0.5, 1000.0)),
        ],
    ),
    (
        "retinex_rgb",
        &[
            ("cut_bright", Between(0.0, 0.4)),
            ("cut_dark", Between(0.0, 0.4)),
            ("restore", Between(0.1, 10000.0)),
            ("sizes", Between(0.5, 1000.0)),
        ],
    ),
    (
        "ringing_mask",
        &[
            ("kept_edges", Between(0.0, 255.0)),
            ("radius", Between(1.0, 16.0)),
            (
                "strong_edges",
                Words("the first from 0 to 255, and the second from 1 more than that to 510"),
            ),
        ],
    ),
    (
        "rife",
        &[
            (
                "rate",
                Words("`2x` to `100x`, or the new frame rate, for example `60`"),
            ),
            ("scene_change", Between(0.0, 1.0)),
        ],
    ),
    ("run_network", &[("extra_plane", Between(0.0, 1.0))]),
    ("sangnom", &[("threshold", Between(0.0, 128.0))]),
    (
        "save",
        &[(
            "quality",
            Words("from 0 to 51 for x264 and x265, and from 1 to 63 for av1"),
        )],
    ),
    ("scene_starts", &[("threshold", Between(0.0, 255.0))]),
    (
        "select_every",
        &[
            ("cycle", Words("1 or more")),
            ("offsets", Words("from 0 to `cycle` minus 1")),
        ],
    ),
    (
        "set_frame_rate",
        &[("rate", Words("above 0, for example `25` or `24000/1001`"))],
    ),
    (
        "set_pixel_aspect",
        &[("aspect", Words("above 0, for example `1` or `32/27`"))],
    ),
    ("shrink", &[("radius", Between(0.0, 64.0))]),
    (
        "smart_median",
        &[
            ("radius", Between(1.0, 3.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "smooth_colours_over_time",
        &[
            ("brightness_most_difference", Above(0.0, 255.0)),
            ("brightness_power", Between(0.1, 10.0)),
            ("brightness_strength", Between(0.0, 1.0)),
            ("frames", Between(1.0, 10.0)),
            ("scene_threshold", Between(0.0, 255.0)),
            ("u_most_difference", Above(0.0, 255.0)),
            ("u_power", Between(0.1, 10.0)),
            ("u_strength", Between(0.0, 1.0)),
            ("v_most_difference", Above(0.0, 255.0)),
            ("v_power", Between(0.1, 10.0)),
            ("v_strength", Between(0.0, 1.0)),
        ],
    ),
    (
        "soothe",
        &[
            ("frames", Between(1.0, 5.0)),
            ("in_space", Between(0.0, 1.0)),
            ("over_time", Between(0.0, 1.0)),
            ("radius", Between(1.0, 10.0)),
            ("scene_threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "steady_camera",
        &[
            (
                "block_size",
                Words("4, 8, 16 or 32, and at least two times `overlap`"),
            ),
            ("frames", Between(1.0, 60.0)),
            ("most_shift", Between(0.0, 1000.0)),
            ("overlap", Words("even, from 0 to half of `block_size`")),
            ("scene_difference", Between(0.0, 16384.0)),
            ("scene_share", Between(0.0, 1.0)),
            ("share", Between(0.0, 1.0)),
            ("smoothness", Between(0.0, 256.0)),
        ],
    ),
    ("subtitle_mask", &[("growth", Between(0.0, 64.0))]),
    (
        "tdeint",
        &[
            ("comb_threshold", Between(0.0, 255.0)),
            ("length", Between(6.0, 16.0)),
            ("max_threshold", Between(0.0, 255.0)),
            ("min_threshold", Between(0.0, 255.0)),
            ("noise", Between(0.0, 255.0)),
            ("still_neighbours", Between(0.0, 8.0)),
            ("widened_by", Between(0.0, 64.0)),
        ],
    ),
    ("temporal_median", &[("frames", Between(1.0, 6.0))]),
    (
        "temporal_smooth",
        &[
            ("chroma_free", Between(0.0, 255.0)),
            ("chroma_threshold", Between(0.0, 255.0)),
            ("frames", Between(1.0, 6.0)),
            ("free", Between(0.0, 255.0)),
            ("full_weight_frames", Between(1.0, 8.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "texture_mask",
        &[
            (
                "blur",
                Words(
                    "`gaussian:0` to `gaussian:64`, `mean:0` to `mean:256` or `binomial:0` to `binomial:256`",
                ),
            ),
            (
                "faintest",
                Words("from 0 to less than the first number of `strongest`"),
            ),
            ("far_edge_strength", Between(0.0, 1530.0)),
            ("near_edge_strength", Between(0.0, 1530.0)),
            ("radius", Between(1.0, 16.0)),
            (
                "strongest",
                Words("from more than the second number of `faintest` to 255"),
            ),
        ],
    ),
    (
        "tone_map",
        &[
            (
                "curve",
                Words(
                    "`hable:1` to `hable:10000`, `mobius:1:0` to `mobius:10000:0.99` or `reinhard:1:0.01` to `reinhard:10000:0.99`",
                ),
            ),
            ("exposure", Between(0.001, 1000.0)),
        ],
    ),
    (
        "trim",
        &[
            ("from", Words("from 0 to the number of the last frame")),
            ("to", Words("from 1 to the number of frames")),
        ],
    ),
    (
        "tweak",
        &[
            ("brightness", Between(-255.0, 255.0)),
            ("contrast", Between(0.0, 100.0)),
            ("hue", Between(-360.0, 360.0)),
            ("saturation", Between(0.0, 100.0)),
        ],
    ),
    (
        "undo_decimation",
        &[
            ("cycle", Between(2.0, 1000.0)),
            ("offset", Words("from 0 to `cycle` minus 2")),
        ],
    ),
    ("vertical_cleaner", &[("modes", Between(0.0, 2.0))]),
    (
        "vine_dehalo",
        &[
            ("blur", Between(0.1, 16.0)),
            ("enlarged_part", Between(0.0, 1.0)),
            ("strength", Between(0.1, 128.0)),
        ],
    ),
    (
        "vinverse",
        &[
            ("kept_if_unlike", Between(0.0, 1.0)),
            ("most_change", Between(0.0, 255.0)),
            ("sharpness", Between(0.0, 20.0)),
        ],
    ),
    (
        "warp_sharp",
        &[
            ("blur_passes", Between(0.0, 32.0)),
            ("chroma_depth", Between(-128.0, 127.0)),
            ("depth", Between(-128.0, 127.0)),
            ("threshold", Between(0.0, 255.0)),
        ],
    ),
    (
        "wnnm",
        &[
            ("block_step", Between(1.0, 8.0)),
            ("followed", Between(1.0, 8.0)),
            ("followed_radius", Between(1.0, 8.0)),
            ("frames", Between(0.0, 4.0)),
            ("radius", Between(2.0, 16.0)),
            ("sigma", Between(0.0, 1000.0)),
        ],
    ),
    (
        "yahr",
        &[
            ("blur_passes", Between(1.0, 16.0)),
            ("depth", Between(1.0, 64.0)),
            ("expand", Between(1.0, 32.0)),
            ("weakest", Between(0.0, 255.0)),
        ],
    ),
];

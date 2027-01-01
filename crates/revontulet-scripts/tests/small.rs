//! The small scripts: masks and edge lines against results of kagefunc and rekt, which are in
//! `data`, and the others against what they have to be.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_colour::ColourExt;
use revontulet_colour::HdrToSdrSettings;
use revontulet_filters::Conversion;
use revontulet_filters::FiltersExt;
use revontulet_scripts::EdgeLine;
use revontulet_scripts::EdgeLinesSettings;
use revontulet_scripts::OverlaySettings;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

const WIDTH: usize = 96;
const HEIGHT: usize = 64;

/// How far from an edge of the picture samples are compared: the originals mirror it there.
const MARGIN: usize = 4;

fn painted(
    layout: PlaneLayout,
    [width, height]: [usize; 2],
    frames: usize,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, layout, width, height);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Limited;
    revontulet_testkit::painted_clip(info, properties, paint)
}

fn clean_sample(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    (90 + (x * 2 + y) % 64 + (x * 7 + y * 13) % 5) as f32
}

fn clean() -> Clip {
    painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, clean_sample)
}

/// Four letters in a box.
fn with_text(letter: f32, border: f32) -> Clip {
    painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, move |at| {
        let Position { x, y, .. } = at;
        let is_letter = (21..57).contains(&x) && (x - 21) % 10 < 6 && (23..35).contains(&y);
        if is_letter {
            letter
        } else if (18..60).contains(&x) && (20..38).contains(&y) {
            border
        } else {
            clean_sample(at)
        }
    })
}

/// Without text, but with a black and a white bar.
fn bars_sample(at: Position) -> f32 {
    match (at.x, at.y) {
        (70..80, 8..22) => 16.0,
        (80..88, 8..22) => 235.0,
        _ => clean_sample(at),
    }
}

fn bars() -> Clip {
    painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, bars_sample)
}

/// The bars with a letter that has a border on one side only, lone dots, and columns that are 8 to
/// 19 steps brighter.
fn uneven() -> Clip {
    painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, |at| {
        let Position { x, y, .. } = at;
        let below = bars_sample(at);
        let dot = (x.wrapping_sub(10)) / 9;
        let is_dot = x >= 10 && (x - 10) % 9 == 0 && dot < 6 && y == 50 + dot % 3 * 3;
        match (x, y) {
            (12..30, 30..44) => 16.0,
            (30..36, 30..44) | (36..44, 33..37) => 235.0,
            (66..90, 46..60) => below + (8 + (x - 66) / 2) as f32,
            _ if is_dot => (below + 130.0).min(255.0),
            _ => below,
        }
    })
}

/// The same picture in floats, with 255 as white.
fn in_floats(clip: &Clip) -> Clip {
    let samples = plane(clip, 0, 0);
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        f32::from(samples[at.y * WIDTH + at.x]) / 255.0
    })
}

/// Samples of a plane, floats in steps of 8 bits.
fn plane(clip: &Clip, n: usize, plane: usize) -> Vec<u8> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    if clip.info().sample == SampleFormat::F32 {
        let rows = frame.rows::<f32>(plane).expect("floats");
        let samples = rows.flatten().map(|sample| (sample * 255.0).round() as u8);
        return samples.collect();
    }
    let rows = frame.rows::<u8>(plane).expect("8 bits");
    rows.flatten().copied().collect()
}

fn check(made: &Clip, expected: &[u8], tolerance: u8) {
    let (width, height) = (made.info().width, made.info().height);
    let made = plane(made, 0, 0);
    assert_eq!(made.len(), expected.len(), "the sizes differ");
    for y in MARGIN..height - MARGIN {
        for x in MARGIN..width - MARGIN {
            let (found, expected) = (made[y * width + x], expected[y * width + x]);
            assert!(
                found.abs_diff(expected) <= tolerance,
                "{x}, {y}: {found}, {expected}"
            );
        }
    }
}

#[test]
fn subtitles_are_found_as_in_the_original() {
    let made = with_text(235.0, 16.0).subtitle_mask(clean(), Some(2));
    let made = made.expect("valid settings");
    check(&made, include_bytes!("data/subtitles.u8"), 1);
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn masks_of_an_uneven_picture_equal_the_original() {
    let made = uneven().subtitle_mask(bars(), Some(0));
    let made = made.expect("valid settings");
    check(&made, include_bytes!("data/subtitles_uneven.u8"), 1);
    revontulet_testkit::check_gpu(&made, 0.0);

    let made = uneven().fading_subtitle_mask(bars(), 5000.0 / 256.0, 0);
    let made = made.expect("valid settings");
    check(&made, include_bytes!("data/subtitles_fading_uneven.u8"), 2);

    let made = in_floats(&uneven()).descale_mask(in_floats(&bars()), [80, 56], 12.75);
    let made = made.expect("valid settings");
    check(&made, include_bytes!("data/descale_mask_uneven.u8"), 1);
}

#[test]
fn weak_subtitles_need_the_other_mask() {
    let mask = with_text(150.0, 60.0).subtitle_mask(clean(), None);
    let mask = plane(&mask.expect("valid settings"), 0, 0);
    assert!(mask.iter().all(|&sample| sample == 0), "{mask:?}");
}

#[test]
fn fading_subtitles_are_found_as_in_the_original() {
    let made = with_text(150.0, 60.0).fading_subtitle_mask(clean(), 5000.0 / 256.0, 3);
    let made = made.expect("valid settings");
    check(&made, include_bytes!("data/subtitles_fading.u8"), 2);
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn what_was_not_enlarged_is_found_as_in_the_original() {
    // In floats, as rounding decides close to the threshold otherwise.
    let clip = in_floats(&with_text(235.0, 16.0));
    let made = clip.descale_mask(in_floats(&clean()), [64, 48], 12.75);
    let made = made.expect("valid settings");
    assert_eq!((made.info().width, made.info().height), (64, 48));
    check(&made, include_bytes!("data/descale_mask.u8"), 1);
    revontulet_testkit::check_gpu(&made, 0.0001);
}

/// Bright grain in the sky, and weak steps in the dark below.
fn night_sample(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    let grain = x * 7 + y * 13;
    let sample = if y < 20 {
        180 + grain % 23
    } else {
        18 + grain % 5 + usize::from(x > 40) * 4 + (x / 12 + y / 9) % 3 * 3
    };
    sample as f32
}

#[test]
fn dark_edges_equal_the_original() {
    let night = painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, night_sample);
    let made = night.dark_edge_mask(1.0).expect("valid settings");
    check(&made, include_bytes!("data/dark_edges.u8"), 2);
}

#[test]
fn flat_pictures_have_no_dark_edges() {
    let flat = painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, |_| 40.0);
    let mask = plane(&flat.dark_edge_mask(1.0).expect("valid settings"), 0, 0);
    assert!(mask.iter().all(|&sample| sample == 0), "{mask:?}");
}

#[test]
fn a_rectangle_is_white_with_soft_rims() {
    let clip = painted(PlaneLayout::Yuv420, [WIDTH, HEIGHT], 2, clean_sample);
    let mask = clip.clone().set_field_order(FieldOrder::TopFirst);
    let mask = mask.area_mask(20..60, 0..30, 4.0).expect("it fits");
    revontulet_testkit::check_gpu(&mask, 1.0);
    let samples = plane(&mask, 1, 0);
    let at = |x: usize, y: usize| samples[y * WIDTH + x];
    for (x, y, expected) in [
        (20, 0, 255),
        (59, 29, 255),
        (19, 5, 204),
        (60, 5, 204),
        (30, 30, 204),
        (16, 5, 51),
        (15, 5, 0),
        // 3 to the side and 4 down are 5 away, and 1 each 1.41.
        (62, 33, 0),
        (60, 30, 183),
        (95, 63, 0),
    ] {
        assert_eq!(at(x, y), expected, "{x}, {y}");
    }
    let hard = clip
        .clone()
        .area_mask(94..96, 63..64, 0.0)
        .expect("it fits");
    let samples = plane(&hard, 0, 0);
    let count = samples.iter().filter(|&&sample| sample == 255).count();
    assert_eq!(count, 2, "only the two samples in the corner");
    assert!(samples.iter().all(|&sample| sample == 0 || sample == 255));

    // The mask of an interlaced clip fits smaller planes too.
    let white = painted(PlaneLayout::Yuv420, [WIDTH, HEIGHT], 2, |_| 200.0);
    let merged = plane(&clip.merge(white, mask).expect("they fit"), 0, 1);
    assert_eq!(merged[5 * WIDTH / 2 + 20], 200, "chroma inside");
    let clean = plane(
        &painted(PlaneLayout::Yuv420, [WIDTH, HEIGHT], 2, clean_sample),
        0,
        1,
    );
    assert_eq!(
        merged[25 * WIDTH / 2 + 20],
        clean[25 * WIDTH / 2 + 20],
        "chroma outside"
    );
}

#[test]
fn rectangles_that_do_not_fit_are_refused() {
    let clip = painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, clean_sample);
    for (name, columns, rows, softness) in [
        ("columns", 5..5, 0..10, 0.0),
        ("columns", 0..WIDTH + 1, 0..10, 0.0),
        ("rows", 0..10, 0..HEIGHT + 1, 0.0),
        ("softness", 0..10, 0..10, f32::NAN),
        ("softness", 0..10, 0..10, -1.0),
        ("softness", 0..10, 0..10, 1000.1),
    ] {
        let error = clip.clone().area_mask(columns, rows, softness);
        let error = error.expect_err(name).to_string();
        assert!(error.contains(name), "{error}");
    }
}

/// As docs/filters.md shows it.
#[test]
fn hdr_video_becomes_ordinary_video() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Yuv420, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Limited;
    properties.colour.primaries = ColourPrimaries::Bt2020;
    properties.colour.transfer = TransferFunction::Pq;
    properties.colour.matrix = MatrixCoefficients::Bt2020NonConstant;
    properties.colour.chroma_location = ChromaLocation::TopLeft;
    // Grey from black to the brightest that PQ has.
    let hdr = revontulet_testkit::painted_clip(info, properties, |at| match at.plane {
        0 => 64.0 + (876 * at.x / (WIDTH - 1)) as f32,
        _ => 512.0,
    });
    let mut to_rgb = Conversion::default();
    to_rgb.sample = Some(SampleFormat::F32);
    to_rgb.layout = Some(PlaneLayout::Rgb);
    let mut to_yuv = Conversion::default();
    to_yuv.sample = Some(SampleFormat::U8);
    to_yuv.layout = Some(PlaneLayout::Yuv420);
    to_yuv.colour.matrix = MatrixCoefficients::Bt709;
    to_yuv.colour.range = ColourRange::Limited;
    to_yuv.colour.chroma_location = ChromaLocation::Left;
    let rgb = hdr.convert(&to_rgb).expect("a valid conversion");
    let sdr = rgb.hdr_to_sdr(&HdrToSdrSettings::default());
    let sdr = sdr.expect("valid settings").convert(&to_yuv);
    let sdr = sdr.expect("a valid conversion");
    revontulet_testkit::check_gpu(&sdr, 1.0);
    let brightness = plane(&sdr, 2, 0);
    let row = &brightness[..WIDTH];
    assert!(row.is_sorted(), "{row:?}");
    assert!((row[0], row[WIDTH - 1]) == (16, 235), "{row:?}");
    let colours = plane(&sdr, 2, 1);
    let is_grey = |sample: &u8| sample.abs_diff(128) <= 1;
    assert!(colours.iter().all(is_grey), "{colours:?}");
    let frame = revontulet_testkit::render_frame(&sdr, 2).expect("it renders");
    let colour = frame.properties().colour;
    assert_eq!(colour.primaries, ColourPrimaries::Bt709);
    assert_eq!(colour.transfer, TransferFunction::Bt709);
}

fn ramp() -> Clip {
    painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, |at| {
        ((at.x * 5 + at.y * 3) % 256) as f32
    })
}

fn lines(protects: bool) -> EdgeLinesSettings {
    let mut settings = EdgeLinesSettings::default();
    settings.rows = vec![
        EdgeLine::new(0, 30.0),
        EdgeLine::new(1, -20.0),
        EdgeLine::new(-1, 12.0),
    ];
    settings.columns = vec![EdgeLine::new(0, -35.0), EdgeLine::new(-2, 45.0)];
    settings.protects_black_and_white = protects;
    settings
}

#[test]
fn edge_lines_equal_the_original() {
    let protected: &[u8] = include_bytes!("data/edge_lines_protected.u8");
    let plain: &[u8] = include_bytes!("data/edge_lines_plain.u8");
    for (protects, expected) in [(true, protected), (false, plain)] {
        let made = ramp().fix_edge_lines(&lines(protects));
        let made = made.expect("valid settings");
        for (place, (found, expected)) in plane(&made, 0, 0).iter().zip(expected).enumerate() {
            let (x, y) = (place % WIDTH, place / WIDTH);
            assert!(
                found.abs_diff(*expected) <= 1,
                "{protects}, {x}, {y}: {found}, {expected}"
            );
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

/// What `FixBorderBrightness` of vs-jetpack makes of this picture.
#[test]
fn edge_lines_of_u_and_v_equal_the_original() {
    let clip = painted(PlaneLayout::Yuv420, [8, 8], 1, |at| {
        (60 + (at.y * 29 + at.x * 17 + at.plane * 11) % 120) as f32
    });
    let line = |line, brighter| EdgeLine::in_planes(line, brighter, [false, true, true]);
    let mut settings = EdgeLinesSettings::default();
    settings.rows = vec![line(0, 30.0), line(-1, -50.0)];
    settings.columns = vec![line(1, -20.0)];
    let made = clip.clone().fix_edge_lines(&settings);
    let made = made.expect("valid settings");
    let expected: [[u8; 16]; 2] = [
        [
            54, 86, 98, 120, 100, 119, 134, 151, 129, 142, 163, 60, 143, 147, 100, 108,
        ],
        [
            68, 98, 112, 134, 111, 128, 145, 162, 140, 151, 174, 71, 148, 103, 106, 114,
        ],
    ];
    assert_eq!(plane(&made, 0, 0), plane(&clip, 0, 0), "Y stays");
    for (number, expected) in [(1, expected[0]), (2, expected[1])] {
        let found = plane(&made, 0, number);
        let is_close = |(found, expected): (&u8, &u8)| found.abs_diff(*expected) <= 1;
        let all_are = found.iter().zip(&expected).all(is_close);
        assert!(all_are, "plane {number}: {found:?}, not {expected:?}");
    }
    revontulet_testkit::check_gpu(&made, 1.0);
}

#[test]
fn edge_lines_of_rgb_change_all_or_the_chosen_planes() {
    let mut settings = EdgeLinesSettings::default();
    settings.protects_black_and_white = false;
    // Twice as bright and half, as black is 0.
    settings.rows = vec![
        EdgeLine::new(0, 50.0),
        EdgeLine::new(1, -50.0),
        EdgeLine::in_planes(2, 50.0, [false, false, true]),
    ];
    let clip = flat(PlaneLayout::Rgb, [16, 16], [40.0, 100.0, 120.0]);
    let made = clip.fix_edge_lines(&settings).expect("valid settings");
    let expected = [[80, 20, 40, 40], [200, 50, 100, 100], [240, 60, 240, 120]];
    for (number, expected) in expected.into_iter().enumerate() {
        let found = plane(&made, 0, number);
        let found = [0, 1, 2, 3].map(|y| found[y * 16]);
        assert_eq!(found, expected, "plane {number}");
    }
}

/// The same row of Y and U, the last column of U, and numbers that limited range does not have.
#[test]
fn planes_have_edge_lines_of_their_own() {
    let u = |line, brighter| EdgeLine::in_planes(line, brighter, [false, true, false]);
    let clip = || flat(PlaneLayout::Yuv420, [8, 8], [40.0, 10.0, 120.0]);
    let mut settings = EdgeLinesSettings::default();
    settings.rows = vec![EdgeLine::new(0, 0.0), u(0, -50.0), u(1, 5.0)];
    settings.columns = vec![u(-1, -100.0)];
    let made = clip().fix_edge_lines(&settings).expect("valid settings");
    let made = &plane(&made, 0, 1)[..12];
    assert_eq!(made, [69, 69, 69, 128, 4, 4, 4, 128, 10, 10, 10, 128]);
    settings.rows = vec![u(0, 5.0), u(-4, 5.0)];
    let error = clip()
        .fix_edge_lines(&settings)
        .expect_err("both are row 0");
    assert!(error.to_string().contains("twice"), "{error}");
}

/// It stays if it is protected, and cannot get brighter.
#[test]
fn edge_lines_know_white_of_rgb_in_10_bits() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Rgb, 8, 8);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    for (protects, brighter) in [(true, -50.0), (false, 50.0)] {
        let properties = FrameProperties::default();
        let clip = revontulet_testkit::painted_clip(info.clone(), properties, |_| 1023.0);
        let mut settings = EdgeLinesSettings::default();
        settings.protects_black_and_white = protects;
        settings.rows = vec![EdgeLine::new(0, brighter)];
        let made = clip.fix_edge_lines(&settings).expect("valid settings");
        assert_eq!(first_stored(&made), 1023, "{protects}");
    }
}

/// U and V have half as many rows here, and a grey clip has none.
#[test]
fn edge_lines_have_to_exist_in_their_planes() {
    let with = |line: isize, planes| {
        let mut settings = EdgeLinesSettings::default();
        settings.rows = vec![EdgeLine::in_planes(line, 5.0, planes)];
        settings
    };
    let clip = |layout| flat(layout, [16, 16], [40.0, 100.0, 120.0]);
    let [only_y, only_u] = [[true, false, false], [false, true, false]];
    for (layout, settings, is_possible) in [
        (PlaneLayout::Yuv420, with(8, only_y), true),
        (PlaneLayout::Yuv420, with(7, only_u), true),
        (PlaneLayout::Yuv420, with(8, only_u), false),
        (PlaneLayout::Yuv444, with(8, only_u), true),
        (PlaneLayout::Grey, with(0, only_u), false),
        (PlaneLayout::Yuv420, with(0, [false; 3]), false),
    ] {
        let made = clip(layout).fix_edge_lines(&settings);
        assert_eq!(made.is_ok(), is_possible, "{layout:?}, {:?}", settings.rows);
    }
}

#[test]
fn impossible_edge_lines_are_refused() {
    let wrong = [
        vec![EdgeLine::new(64, 5.0)],
        vec![EdgeLine::new(-65, 5.0)],
        vec![EdgeLine::new(0, 100.5)],
        vec![EdgeLine::new(0, f32::NAN)],
        vec![EdgeLine::new(63, 5.0), EdgeLine::new(-1, 5.0)],
        vec![EdgeLine::new(0, 5.0); 65],
    ];
    for rows in wrong {
        let mut settings = EdgeLinesSettings::default();
        settings.rows = rows;
        let made = ramp().fix_edge_lines(&settings);
        assert!(made.is_err(), "{:?}", settings.rows);
    }
}

/// Frames of one brightness, `first` in the first and one more in each after it.
fn counting(first: usize, frames: usize) -> Clip {
    painted(PlaneLayout::Grey, [16, 16], frames, move |at| {
        (first + at.frame) as f32
    })
}

fn brightness(clip: &Clip) -> Vec<u8> {
    let frames = 0..clip.info().frame_count;
    frames.map(|n| plane(clip, n, 0)[0]).collect()
}

#[test]
fn a_crossfade_goes_evenly_from_one_clip_to_the_next() {
    // Frames 20 to 24, and 120 to 125.
    let made = counting(20, 5).crossfade(counting(120, 6), 3);
    let made = made.expect("valid settings");
    // 22 to 24 with a quarter, a half and three quarters of the 98 more that `next` has.
    assert_eq!(brightness(&made), [20, 21, 47, 72, 98, 123, 124, 125]);
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn a_crossfade_may_take_none_or_all_frames() {
    let none = counting(20, 2).crossfade(counting(120, 2), 0);
    assert_eq!(brightness(&none.expect("valid")), [20, 21, 120, 121]);
    let all = counting(20, 1).crossfade(counting(120, 1), 1);
    assert_eq!(brightness(&all.expect("valid")), [70]);
    let but_one = counting(20, 2).crossfade(counting(120, 1), 1);
    assert_eq!(brightness(&but_one.expect("valid")), [20, 71]);
    assert!(counting(20, 2).crossfade(counting(120, 9), 3).is_err());
}

/// One number for each plane.
fn flat(layout: PlaneLayout, size: [usize; 2], colours: [f32; 3]) -> Clip {
    painted(layout, size, 1, move |at| colours[at.plane])
}

#[test]
fn an_overlay_goes_where_it_belongs() {
    let layouts = [PlaneLayout::Yuv420, PlaneLayout::Yuv444, PlaneLayout::Rgb];
    // Inside, over the top left corner, over the bottom right one, larger than the clip.
    let places = [
        ([4, 6], [8, 4]),
        ([-4, -2], [8, 4]),
        ([12, 14], [8, 4]),
        ([-2, -2], [24, 24]),
    ];
    for layout in layouts {
        for ([column, row], size) in places {
            let mut settings = OverlaySettings::default();
            (settings.column, settings.row) = (column, row);
            let over = flat(layout, size, [200.0, 90.0, 160.0]);
            let clip = flat(layout, [16, 16], [50.0, 120.0, 130.0]);
            let made = clip.overlay(over, &settings).expect("valid settings");
            for number in 0..3 {
                let small = layout == PlaneLayout::Yuv420 && number > 0;
                let step = if small { 2 } else { 1 };
                for (place, found) in plane(&made, 0, number).into_iter().enumerate() {
                    let width = 16 / step;
                    let x = (place % width * step).cast_signed() - column;
                    let y = (place / width * step).cast_signed() - row;
                    let [across, down] = size.map(usize::cast_signed);
                    let is_over = (0..across).contains(&x) && (0..down).contains(&y);
                    let colours = if is_over {
                        [200, 90, 160]
                    } else {
                        [50, 120, 130]
                    };
                    assert_eq!(
                        found, colours[number],
                        "{layout:?} {column} {row} {number} {place}"
                    );
                }
            }
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

#[test]
fn an_overlay_is_cut_at_the_right_side() {
    let over = || {
        painted(PlaneLayout::Grey, [8, 4], 1, |at| {
            (100 + at.y * 10 + at.x) as f32
        })
    };
    let clip = || flat(PlaneLayout::Grey, [16, 16], [50.0; 3]);
    let mut settings = OverlaySettings::default();
    (settings.column, settings.row) = (-5, -1);
    let made = clip().overlay(over(), &settings).expect("valid settings");
    assert_eq!(plane(&made, 0, 0)[..4], [115, 116, 117, 50]);
    (settings.column, settings.row) = (13, 15);
    let made = clip().overlay(over(), &settings).expect("valid settings");
    assert_eq!(plane(&made, 0, 0)[15 * 16 + 12..], [50, 100, 101, 102]);
}

#[test]
fn an_overlay_outside_of_the_clip_changes_nothing() {
    for (column, row) in [(16, 0), (0, 16), (-8, 0), (0, -4)] {
        let mut settings = OverlaySettings::default();
        (settings.column, settings.row) = (column, row);
        let over = flat(PlaneLayout::Grey, [8, 4], [200.0; 3]);
        let clip = flat(PlaneLayout::Grey, [16, 16], [50.0; 3]);
        let made = clip.overlay(over, &settings).expect("valid settings");
        let made = plane(&made, 0, 0);
        assert!(made.iter().all(|&sample| sample == 50), "{column} {row}");
    }
}

#[test]
fn mask_and_opacity_count_together() {
    let mut settings = OverlaySettings::default();
    settings.opacity = 0.5;
    settings.mask = Some(painted(PlaneLayout::Grey, [16, 16], 1, |at| {
        if at.x < 8 { 255.0 } else { 0.0 }
    }));
    let over = flat(PlaneLayout::Yuv420, [16, 16], [200.0, 90.0, 160.0]);
    let clip = flat(PlaneLayout::Yuv420, [16, 16], [50.0, 120.0, 130.0]);
    let made = clip.overlay(over, &settings).expect("valid settings");
    // Half of 255 is rounded to 128 in the mask.
    assert_eq!(plane(&made, 0, 0)[..16], [[125; 8], [50; 8]].concat());
    assert_eq!(plane(&made, 0, 1)[..8], [[105; 4], [120; 4]].concat());
}

#[test]
fn impossible_overlays_are_refused() {
    let clip = || flat(PlaneLayout::Yuv420, [16, 16], [50.0; 3]);
    let mut odd = OverlaySettings::default();
    odd.row = 3;
    assert!(clip().overlay(clip(), &odd).is_err());
    let narrow = || flat(PlaneLayout::Yuv422, [16, 16], [50.0; 3]);
    assert!(
        narrow().overlay(narrow(), &odd).is_ok(),
        "rows are whole in 4:2:2"
    );
    let mut between = OverlaySettings::default();
    between.column = 3;
    let error = narrow()
        .overlay(narrow(), &between)
        .expect_err("it cuts U and V");
    assert!(error.to_string().contains("overlay"), "{error}");
    let mut strong = OverlaySettings::default();
    strong.opacity = 1.5;
    assert!(clip().overlay(clip(), &strong).is_err());
    let mut other = OverlaySettings::default();
    other.mask = Some(flat(PlaneLayout::Grey, [8, 16], [50.0; 3]));
    assert!(clip().overlay(clip(), &other).is_err());
    let grey = flat(PlaneLayout::Grey, [16, 16], [50.0; 3]);
    assert!(clip().overlay(grey, &OverlaySettings::default()).is_err());
}

/// A flat clip in another sample format, with `sample` as the number that is stored.
fn stored(sample_format: SampleFormat, sample: f32) -> Clip {
    let shape = FrameShape::new(sample_format, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |_| sample)
}

fn first_stored(clip: &Clip) -> u16 {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    frame
        .rows::<u16>(0)
        .expect("16 bits")
        .flatten()
        .copied()
        .next()
        .expect("a sample")
}

#[test]
fn white_masks_show_all_of_the_overlay_in_every_format() {
    let formats = [(SampleFormat::U10, 1023.0), (SampleFormat::U16, 65535.0)];
    for (format, white) in formats {
        let [dark, bright] = [16.0, 235.0].map(|steps| (steps * (white + 1.0) / 256.0_f32).floor());
        for (below, above) in [(dark, bright), (bright, dark)] {
            let mut settings = OverlaySettings::default();
            settings.mask = Some(stored(format, white));
            let made = stored(format, below).overlay(stored(format, above), &settings);
            let made = made.expect("valid settings");
            assert_eq!(f32::from(first_stored(&made)), above, "{format:?} {below}");
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

#[test]
fn masks_reach_white_in_every_format() {
    for (format, white) in [(SampleFormat::U10, 1023), (SampleFormat::U16, 65535)] {
        let step = (white + 1) as f32 / 256.0;
        let shape = FrameShape::new(format, PlaneLayout::Grey, WIDTH, HEIGHT);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = |other: bool| {
            let paint = move |at: Position| {
                let text = if at.x < 48 { 16.0 } else { 235.0 };
                (if other { 120.0 } else { text }) * step
            };
            revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
        };
        let masks = [
            clip(false).subtitle_mask(clip(true), Some(4)),
            clip(false).fading_subtitle_mask(clip(true), 20.0, 4),
            clip(false).descale_mask(clip(true), [WIDTH, HEIGHT], 13.0),
            clip(false).area_mask(0..4, 0..4, 0.0),
        ];
        for (number, mask) in masks.into_iter().enumerate() {
            let mask = mask.expect("valid settings");
            let frame = revontulet_testkit::render_frame(&mask, 0).expect("it renders");
            let most = frame.rows::<u16>(0).expect("16 bits").flatten().max();
            assert_eq!(
                most.copied().map(i32::from),
                Some(white),
                "{format:?} {number}"
            );
        }
    }
}

#[test]
fn edge_lines_change_the_brightness_alone() {
    let mut settings = lines(false);
    settings.rows.push(EdgeLine::new(5, 0.0));
    let clip = || flat(PlaneLayout::Yuv444, [16, 16], [5.0, 90.0, 160.0]);
    let made = clip().fix_edge_lines(&settings).expect("valid settings");
    for (number, sample) in [(1, 90), (2, 160)] {
        let made = plane(&made, 0, number);
        assert!(made.iter().all(|&found| found == sample), "{made:?}");
    }
    let brightness = plane(&made, 0, 0);
    assert_eq!(brightness[5 * 16 + 5], 5, "0 leaves a row as it is");
    assert_ne!(brightness[5], 5, "the first row changes");
}

#[test]
fn a_subtitle_mask_grows_with_the_width_by_default() {
    let wide = |growth| {
        let text = |at: Position| {
            if (200..203).contains(&at.x) {
                16.0
            } else {
                235.0
            }
        };
        let clip = painted(PlaneLayout::Grey, [400, 16], 1, text);
        let clean = painted(PlaneLayout::Grey, [400, 16], 1, |_| 120.0);
        plane(
            &clip.subtitle_mask(clean, growth).expect("valid settings"),
            0,
            0,
        )
    };
    assert_eq!(wide(None), wide(Some(2)), "one for each 200 columns");
    assert_ne!(wide(None), wide(Some(3)));
}

#[test]
fn a_letter_and_its_border_may_be_four_samples_apart() {
    // From black to white in steps of 40, of which three are too few.
    let text = |at: Position| (16.0 + (at.x.max(40) - 40) as f32 * 40.0).min(235.0);
    let clip = painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, text);
    let clean = painted(PlaneLayout::Grey, [WIDTH, HEIGHT], 1, |_| 120.0);
    let mask = plane(
        &clip.subtitle_mask(clean, Some(0)).expect("valid settings"),
        0,
        0,
    );
    assert_eq!(mask[32 * WIDTH + 38], 255, "{:?}", &mask[..WIDTH]);
}

#[test]
fn edge_lines_of_floats_count_from_black_at_0() {
    let mut settings = EdgeLinesSettings::default();
    settings.rows = vec![EdgeLine::new(0, 50.0)];
    let made = stored(SampleFormat::F32, 0.2).fix_edge_lines(&settings);
    // Twice as bright.
    let made = plane(&made.expect("valid settings"), 0, 0);
    assert_eq!([made[0], made[WIDTH]], [102, 51]);
}

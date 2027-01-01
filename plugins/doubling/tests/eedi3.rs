//! `eedi3`, against results of vszip, which are in `data`, and on the GPU.

mod common;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Eedi3DirectionCheck;
use revontulet_doubling::Eedi3Settings;
use revontulet_doubling::Eedi3Strictness;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_doubling::SangnomSettings;
use revontulet_testkit::Position;

const WIDTH: usize = 400;
const HEIGHT: usize = 88;

type Paint = fn(Position) -> f32;

/// Lines at several angles with grain, and a part without edges. All in a flat frame, as the
/// original mirrors pictures at their edges, where they repeat here.
fn lines(at: Position) -> f32 {
    let Position { x, y, .. } = at;
    if !(60..340).contains(&x) || !(12..76).contains(&y) {
        return 100.0;
    }
    if y > 56 && x > 140 && x < 260 {
        return (90 + (x * 3 + y * 5) % 40) as f32;
    }
    let grain = (x * 7919 + y * 104_729) * (x + y * 31 + 17) % 1009 / 130;
    let line = if x < 200 {
        if (x + y * 7) % 60 < 9 { 190 } else { 60 }
    } else if (x * 2 + (87 - y) * 21) % 170 < 30 {
        30
    } else {
        170
    };
    (line + grain) as f32
}

fn stripes(at: Position) -> f32 {
    ((at.x * 5 + at.y * 3) % 256) as f32
}

fn picture(paint: Paint) -> Clip {
    picture_in(SampleFormat::U8, paint)
}

fn picture_in(sample: SampleFormat, paint: Paint) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = move |at: Position| paint(at) * common::step(sample);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// The rows of the first plane as numbers.
fn numbers<T: Sample + Into<f32>>(frame: &Frame) -> Vec<Vec<f32>> {
    let rows = frame.rows::<T>(0).expect("it has this type");
    rows.map(|row| row.iter().map(|&sample| sample.into()).collect())
        .collect()
}

/// Keeps one field in all planes, and makes the other one.
fn replaced(kept: KeptField) -> FilledRows {
    FilledRows::replaced(kept, [true; 3])
}

/// Compares the rows that were made. `allowed` is how many of 1000 samples may differ by more
/// than one step. In rows that are nearly flat many paths cost nearly the same, so that rounding
/// decides, and the check carries small differences on to the rows below.
fn check(rows: FilledRows, settings: &Eedi3Settings, expected: &[u8], allowed: usize) {
    let made_first = match rows {
        FilledRows::Replaced { kept, .. } | FilledRows::Doubled(kept) => {
            usize::from(kept == KeptField::Top)
        }
        _ => panic!("the original has nothing like it here"),
    };
    let made = picture(lines)
        .eedi3(rows, settings)
        .expect("valid settings");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let rows = frame.rows::<u8>(0).expect("8 bits");
    let rows: Vec<&[u8]> = rows.skip(made_first).step_by(2).collect();
    assert_eq!(rows.len() * WIDTH, expected.len(), "the sizes differ");
    let (mut wrong, mut count) = (0, 0);
    let pairs = rows.iter().zip(expected.as_chunks::<WIDTH>().0);
    for (row, expected) in pairs {
        for (found, expected) in row.iter().zip(expected) {
            wrong += usize::from(found.abs_diff(*expected) > 1);
            count += 1;
        }
    }
    assert!(wrong * 1000 <= allowed * count, "{wrong} of {count} differ");
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn default_settings_equal_the_original() {
    let settings = Eedi3Settings::default();
    check(
        replaced(KeptField::Top),
        &settings,
        include_bytes!("data/eedi3_default.u8"),
        2,
    );
}

#[test]
fn directions_without_a_check_equal_the_original() {
    let mut settings = Eedi3Settings::default();
    settings.check = None;
    check(
        replaced(KeptField::Bottom),
        &settings,
        include_bytes!("data/eedi3_unchecked.u8"),
        1,
    );
}

#[test]
fn other_settings_equal_the_original() {
    let mut settings = Eedi3Settings::default();
    settings.connects = 0.4;
    settings.steepens = 0.1;
    settings.straightens = 5.0;
    settings.radius = 3;
    settings.most_reach = 12;
    let mut strict = Eedi3DirectionCheck::default();
    strict.strictness = Eedi3Strictness::Most;
    strict.difference = 20.0;
    strict.change = 30.0;
    strict.reach = 8.0;
    settings.check = Some(strict);
    check(
        replaced(KeptField::Top),
        &settings,
        include_bytes!("data/eedi3_changed.u8"),
        1,
    );

    let mut settings = Eedi3Settings::default();
    settings.connects = 0.6;
    settings.steepens = 0.05;
    settings.straightens = 50.0;
    settings.radius = 0;
    settings.most_reach = 33;
    let mut loose = Eedi3DirectionCheck::default();
    loose.strictness = Eedi3Strictness::Least;
    settings.check = Some(loose);
    check(
        replaced(KeptField::Bottom),
        &settings,
        include_bytes!("data/eedi3_least.u8"),
        18,
    );
}

#[test]
fn a_guide_counts_as_in_the_original() {
    let mut settings = Eedi3Settings::default();
    settings.fallback = Some(picture(stripes));
    check(
        replaced(KeptField::Top),
        &settings,
        include_bytes!("data/eedi3_guide.u8"),
        18,
    );
}

#[test]
fn twice_the_height_equals_the_original() {
    let settings = Eedi3Settings::default();
    check(
        FilledRows::Doubled(KeptField::Bottom),
        &settings,
        include_bytes!("data/eedi3_doubled.u8"),
        5,
    );
}

/// Limits are in steps of 8-bit video in every format.
#[test]
fn more_bits_equal_the_original_in_16_bits() {
    // Rounded to 8 bits afterwards.
    let expected = include_bytes!("data/eedi3_deep.u8");
    for sample in [SampleFormat::U10, SampleFormat::U16, SampleFormat::F32] {
        let clip = picture_in(sample, lines);
        let made = clip
            .eedi3(replaced(KeptField::Top), &Eedi3Settings::default())
            .expect("valid settings");
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        let rows = match sample {
            SampleFormat::F32 => numbers::<f32>(&frame),
            _ => numbers::<u16>(&frame),
        };
        let found = rows.iter().skip(1).step_by(2).flatten();
        let wrong = found
            .zip(expected)
            .filter(|&(found, &expected)| {
                (found / common::step(sample) - f32::from(expected)).abs() > 1.5
            })
            .count();
        // As many as in 8 bits.
        assert!(wrong * 1000 <= 2 * expected.len(), "{sample:?}: {wrong}");
    }
}

/// With limits near 0 the guide is all that is left.
#[test]
fn each_frame_and_plane_has_its_own_guide() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::BottomFirst;
    let size = (64, 32);
    let layout = PlaneLayout::Yuv444;
    let clip = common::clip(SampleFormat::U8, layout, size, properties);
    let shape = FrameShape::new(SampleFormat::U8, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, 4).expect("a valid clip");
    let paint = |at: Position| (at.frame * 50 + at.plane * 15 + at.y % 9) as f32;
    let guide = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = Eedi3Settings::default();
    let rows = FilledRows::of_both_fields(FieldOrder::Unspecified);
    settings.fallback = Some(guide);
    let mut strict = Eedi3DirectionCheck::default();
    (strict.difference, strict.change, strict.reach) = (1e-6, 1e-6, 1e30);
    settings.check = Some(strict);
    let made = clip.eedi3(rows, &settings).expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.0);
    for frame in 0..4 {
        let found = revontulet_testkit::render_frame(&made, frame).expect("it renders");
        for plane in 0..3 {
            let rows = found.rows::<u8>(plane).expect("8 bits");
            // The bottom field comes first, so its rows are there in even frames.
            for (y, row) in rows.enumerate().skip(2).take(size.1 - 4) {
                if y % 2 == frame % 2 {
                    let expected = (frame * 50 + plane * 15 + y % 9) as u8;
                    assert_eq!(row, [expected; 64], "frame {frame}, plane {plane}, row {y}");
                }
            }
        }
    }
}

#[test]
fn interlaced_guides_are_refused_where_the_result_is_not() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (64, 32), properties);
    let mut settings = Eedi3Settings::default();
    let rows = FilledRows::of_first_fields(FieldOrder::Unspecified);
    settings.fallback = Some(clip.clone());
    let made = clip.clone().eedi3(rows, &settings).expect("valid settings");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("the guide is interlaced");
    assert!(error.to_string().contains("fallback"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 0, "fallback");
    // Here the caller says which rows are kept, whatever the frames state.
    let made = clip
        .eedi3(replaced(KeptField::Top), &settings)
        .expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn progressive_frames_pass_with_a_guide() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::Progressive;
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, (64, 32), properties);
    let mut settings = Eedi3Settings::default();
    let rows = FilledRows::of_first_fields(FieldOrder::Unspecified);
    settings.fallback = Some(
        clip.clone()
            .eedi3(replaced(KeptField::Top), &Eedi3Settings::default())
            .expect("valid settings"),
    );
    let made = clip.clone().eedi3(rows, &settings).expect("valid settings");
    let [found, expected] =
        [&made, &clip].map(|clip| revontulet_testkit::render_frame(clip, 1).expect("it renders"));
    assert_eq!(
        numbers::<u8>(&found),
        numbers::<u8>(&expected),
        "it changed"
    );
    revontulet_testkit::check_gpu(&made, 0.0);
}

/// Switching a limit off with the largest number, or taking hardly any.
#[test]
fn extreme_limits_are_the_same_on_the_gpu() {
    for sample in [SampleFormat::U8, SampleFormat::U16, SampleFormat::F32] {
        let size = (150, 36);
        let clip = common::clip(sample, PlaneLayout::Grey, size, FrameProperties::default());
        for limit in [f32::MAX, 2.0, 1e-45] {
            let mut settings = Eedi3Settings::default();
            let mut check = Eedi3DirectionCheck::default();
            (check.difference, check.change, check.reach) = (limit, limit, limit);
            settings.check = Some(check);
            let made = clip
                .clone()
                .eedi3(replaced(KeptField::Top), &settings)
                .expect("valid settings");
            let is_float = sample == SampleFormat::F32;
            revontulet_testkit::check_gpu(&made, if is_float { 1e-4 } else { 0.0 });
        }
    }
}

/// What is no number must not decide directions in another way on the GPU.
#[test]
fn a_sample_that_is_no_number_is_the_same_on_the_gpu() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 160, 24);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| match (at.x, at.y) {
        (70, 10) => f32::NAN,
        _ => common::edge(at) / 255.0,
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let mut settings = Eedi3Settings::default();
    settings.check = None;
    let made = clip
        .clone()
        .eedi3(replaced(KeptField::Top), &settings)
        .expect("valid settings");
    revontulet_testkit::check_gpu(&made, 1e-5);
    let made = clip
        .sangnom(replaced(KeptField::Top), &SangnomSettings::default())
        .expect("valid settings");
    revontulet_testkit::check_gpu(&made, 1e-5);
}

/// All is in whole numbers, but for floats.
#[test]
fn all_formats_are_the_same_on_the_gpu() {
    // At the same time, as each waits for its shaders.
    std::thread::scope(|scope| {
        for (sample, layout, kept) in [
            (SampleFormat::U8, PlaneLayout::Yuv420, KeptField::Top),
            (SampleFormat::U10, PlaneLayout::Yuv422, KeptField::Bottom),
            (SampleFormat::U16, PlaneLayout::Rgb, KeptField::Top),
            (SampleFormat::F32, PlaneLayout::Yuv444, KeptField::Bottom),
        ] {
            scope.spawn(move || {
                let size = (150, 36);
                let clip = common::clip(sample, layout, size, FrameProperties::default());
                let check = |rows: FilledRows, settings: &Eedi3Settings| {
                    let made = clip.clone().eedi3(rows, settings).expect("valid settings");
                    let is_float = sample == SampleFormat::F32;
                    revontulet_testkit::check_gpu(&made, if is_float { 1e-5 } else { 0.0 });
                };
                check(replaced(kept), &Eedi3Settings::default());
                // Another picture in each plane, and one plane that stays.
                let other = clip
                    .clone()
                    .sangnom(replaced(kept), &SangnomSettings::default());
                let mut settings = Eedi3Settings::default();
                settings.fallback = Some(other.expect("valid settings"));
                check(FilledRows::replaced(kept, [true, false, true]), &settings);
            });
        }
    });
}

/// The columns of a picture that is turned are the rows of the other one.
#[test]
fn twice_the_width_is_twice_the_height_turned() {
    let size = [90, 70];
    let clip = |is_turned: bool| {
        let [width, height] = if is_turned { [size[1], size[0]] } else { size };
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, height);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        revontulet_testkit::painted_clip(info, FrameProperties::default(), move |mut at| {
            if is_turned {
                (at.x, at.y) = (at.y, at.x);
            }
            lines(at)
        })
    };
    for field in [KeptField::Top, KeptField::Bottom] {
        let made = [
            (false, FilledRows::Doubled(field)),
            (true, FilledRows::DoubledWidth(field)),
        ];
        let [upright, turned] = made.map(|(is_turned, rows)| {
            let mut settings = Eedi3Settings::default();
            // Another picture of the size of the result.
            let mut simple = settings.clone();
            simple.check = None;
            settings.fallback = Some(
                clip(is_turned)
                    .eedi3(rows.clone(), &simple)
                    .expect("valid settings"),
            );
            let made = clip(is_turned)
                .eedi3(rows, &settings)
                .expect("valid settings");
            revontulet_testkit::check_gpu(&made, 0.0);
            let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
            let rows = frame.rows::<u8>(0).expect("8 bits");
            rows.map(<[u8]>::to_vec).collect::<Vec<_>>()
        });
        for (y, row) in upright.iter().enumerate() {
            for (x, &sample) in row.iter().enumerate() {
                assert_eq!(sample, turned[x][y], "{field:?} {x} {y}");
            }
        }
    }
}

#[test]
fn fields_become_frames_with_a_guide_of_twice_the_length() {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let size = (64, 32);
    let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, size, properties);
    let mut settings = Eedi3Settings::default();
    let rows = FilledRows::of_both_fields(FieldOrder::Unspecified);
    let guide = clip
        .clone()
        .eedi3(rows.clone(), &settings)
        .expect("valid settings");
    assert_eq!(guide.info().frame_count, 4);
    settings.fallback = Some(clip.clone());
    let error = clip
        .clone()
        .eedi3(rows.clone(), &settings)
        .expect_err("it is too short");
    assert!(error.to_string().contains("fallback"), "{error}");
    settings.fallback = Some(guide);
    let made = clip.eedi3(rows, &settings).expect("valid settings");
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn tiny_pictures_work() {
    for size in [(1, 2), (2, 4), (3, 6), (46, 2)] {
        let properties = FrameProperties::default();
        let clip = common::clip(SampleFormat::U8, PlaneLayout::Grey, size, properties);
        let made = clip
            .eedi3(replaced(KeptField::Top), &Eedi3Settings::default())
            .expect("valid settings");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

#[test]
fn impossible_settings_are_refused() {
    let wrong: [fn(&mut Eedi3Settings); 8] = [
        |settings| settings.connects = -0.1,
        |settings| settings.connects = 0.8,
        |settings| settings.steepens = f32::NAN,
        |settings| settings.straightens = 10_001.0,
        |settings| settings.radius = 4,
        |settings| settings.most_reach = 0,
        |settings| settings.most_reach = 41,
        |settings| settings.check.as_mut().expect("it is on").change = 0.0,
    ];
    for (number, change) in wrong.into_iter().enumerate() {
        let mut settings = Eedi3Settings::default();
        change(&mut settings);
        assert!(
            picture(lines)
                .eedi3(replaced(KeptField::Top), &settings)
                .is_err(),
            "number {number}"
        );
    }
}

/// The largest numbers that can be: all sums have to fit.
#[test]
fn extreme_settings_and_samples_are_the_same_on_the_gpu() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 160, 16);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| {
        if (at.x * 7 + at.y * 5) % 11 < 5 {
            1e9
        } else {
            -1e9
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    for [connects, steepens] in [[1.0, 0.0], [0.0, 1.0], [0.0, 0.0]] {
        let mut settings = Eedi3Settings::default();
        (settings.connects, settings.steepens) = (connects, steepens);
        (settings.radius, settings.most_reach) = (3, 40);
        settings.straightens = 10_000.0;
        settings.check = None;
        let made = clip
            .clone()
            .eedi3(replaced(KeptField::Top), &settings)
            .expect("valid settings");
        revontulet_testkit::check_gpu(&made, 1000.0);
    }
}

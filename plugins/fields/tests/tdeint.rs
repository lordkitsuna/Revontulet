//! `tdeint`, against checksums of what the original's own C++ code makes, and on the GPU.

mod common;
mod properties;

use std::thread;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_fields::CombMetric;
use revontulet_fields::FieldsExt;
use revontulet_fields::TdeintAgreement;
use revontulet_fields::TdeintContrast;
use revontulet_fields::TdeintNeighbours;
use revontulet_fields::TdeintSettings;
use revontulet_testkit::Position;

const SIZE: (usize, usize) = (96, 64);

/// A number from 0 to 1008 that looks random.
fn scrambled(a: usize, b: usize) -> usize {
    (a * 7919 + b * 104_729 + 12_345) * (a + b * 31 + 17) % 1009
}

/// A noisy picture of 8 bits in four columns: one stands still, two change now and then,
/// and one always moves. Every setting makes a difference on it.
fn patchy(at: Position) -> f32 {
    let scale = if at.plane == 0 { 1 } else { 2 };
    let (x, y) = (at.x * scale, at.y * scale);
    let field = 2 * at.frame + at.y % 2;
    let noise = scrambled(x + y * 96 + field * 6151, 7 + at.plane) % 5;
    let noise = noise as f32 - 2.0;
    let shape = if (x / 6 + y / 8) % 2 == 1 {
        (x * 5 + y * 3) % 40
    } else {
        (x * 2 + y * 7) % 60
    };
    let (change, noise) = match x / 24 {
        0 => (0, noise),
        1 => (scrambled(field / 7, 3 + y / 16) % 4 * 9, noise),
        2 => {
            let length = if y < 32 { 9 } else { 13 };
            (scrambled(field / length, 11) % 3 * 9, noise * 2.0)
        }
        _ => (field * 5, 0.0),
    };
    (90 + shape + change % 50) as f32 + noise
}

fn stated(order: FieldOrder) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    properties
}

fn patchy_clip(sample: SampleFormat, layout: PlaneLayout, frames: usize) -> Clip {
    let shape = FrameShape::new(sample, layout, SIZE.0, SIZE.1);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let paint = move |at| patchy(at) * step;
    revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint)
}

/// A change to the settings, and the checksum of what the original makes with it.
type Case = (fn(&mut TdeintSettings), u32);

#[test]
fn all_settings_equal_the_original() {
    let clip = patchy_clip(SampleFormat::U8, PlaneLayout::Yuv420, 24);
    let cases: [Case; 23] = [
        (|_| (), 0x5674_f306),
        (|with| with.length = 6, 0x494d_eaa3),
        (|with| with.length = 7, 0xaef8_31ed),
        (|with| with.length = 9, 0xd91a_5e5b),
        (|with| with.length = 16, 0x6aa4_9bae),
        (|with| with.agreement = TdeintAgreement::Never, 0xa959_a00e),
        (|with| with.agreement = TdeintAgreement::Always, 0x94ea_ad70),
        (|with| with.neighbours = TdeintNeighbours::Four, 0x0399_6d56),
        (
            |with| {
                (with.neighbours, with.contrast) = (TdeintNeighbours::Four, TdeintContrast::Largest)
            },
            0x284e_a787,
        ),
        (|with| with.contrast = TdeintContrast::Largest, 0xe837_cdfa),
        (
            |with| {
                (with.neighbours, with.contrast) = (TdeintNeighbours::Four, TdeintContrast::Range)
            },
            0x6ed9_c8e6,
        ),
        (|with| with.contrast = TdeintContrast::Range, 0xb385_5131),
        (|with| with.noise = 0.0, 0xdf48_5ea8),
        (|with| with.min_threshold = 9.0, 0xd4e1_8829),
        (|with| with.max_threshold = 8.0, 0x93a7_b3c0),
        (|with| with.still_neighbours = 0, 0xc904_3a6b),
        (|with| with.still_neighbours = 6, 0x6d56_2f55),
        (|with| with.comb_threshold = Some(6.0), 0xb0e9_51bd),
        (
            |with| (with.comb_threshold, with.comb_metric) = (Some(6.0), CombMetric::Product),
            0x2f75_8769,
        ),
        (|with| with.widened_by = 3, 0x1efc_a720),
        (|with| with.links_planes = false, 0x8477_d892),
        (|with| with.both_fields = false, 0x65c3_7764),
        (|with| with.order = FieldOrder::BottomFirst, 0x4eb8_7bf3),
    ];
    let check = |&(change, expected): &Case| {
        let mut settings = TdeintSettings::default();
        settings.order = FieldOrder::TopFirst;
        change(&mut settings);
        let made = clip.clone().tdeint(&settings).expect("valid");
        let found = revontulet_testkit::crc_32(&common::raw(&made));
        assert_eq!(found, expected, "{settings:?}");
        revontulet_testkit::check_gpu(&made, 0.0);
    };
    // Some at once, because each takes seconds.
    thread::scope(|scope| {
        for some in cases.chunks(4) {
            scope.spawn(|| some.iter().for_each(check));
        }
    });
}

/// Other formats, with default settings.
#[test]
fn other_formats_equal_the_original() {
    for (sample, layout, expected) in [
        (SampleFormat::U8, PlaneLayout::Yuv422, 0x6bb9_ab58),
        (SampleFormat::U8, PlaneLayout::Yuv444, 0x7117_c88e),
        (SampleFormat::U10, PlaneLayout::Yuv420, 0xf1cd_f8c4),
    ] {
        let clip = patchy_clip(sample, layout, 24);
        let made = clip.tdeint(&TdeintSettings::default()).expect("valid");
        let found = revontulet_testkit::crc_32(&common::raw(&made));
        assert_eq!(found, expected, "{sample:?} {layout:?}");
        revontulet_testkit::check_gpu(&made, 0.0);
    }
}

/// In 4:2:0, the last row of the colours may belong to one row of the brightness that is
/// filled in, and not to two.
#[test]
fn the_last_row_of_colours_is_linked() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 8, 14);
    let info = ClipInfo::try_new(shape, 12).expect("a valid clip");
    // The brightness always changes. In the colours only the fields differ.
    let paint = |at: Position| match at.plane {
        0 => (at.frame * 97 % 200) as f32,
        _ => (100 + 50 * (at.y % 2)) as f32,
    };
    let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint);
    let mut settings = TdeintSettings::default();
    for links_planes in [true, false] {
        settings.links_planes = links_planes;
        let made = clip.clone().tdeint(&settings).expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0);
        // Frame 13 keeps the bottom field, so even rows are filled in.
        let frame = common::rendered(&made, 13);
        for row in frame.rows::<u8>(1).expect("bytes").step_by(2) {
            assert_eq!(row, [if links_planes { 150 } else { 100 }; 4]);
        }
    }
}

/// An infinite sample does not spoil the marks where some are missing.
#[test]
fn infinite_samples_are_the_same_on_the_gpu() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 8).expect("a valid clip");
    let paint = |at: Position| {
        if (at.x, at.y) == (8, 5) {
            f32::INFINITY
        } else {
            0.5
        }
    };
    let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::TopFirst), paint);
    let mut settings = TdeintSettings::default();
    settings.length = 6;
    let made = clip.tdeint(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    // It stands still, and so it stays, although marks of frames before the clip miss.
    let frame = common::rendered(&made, 4);
    let row = frame
        .rows::<f32>(0)
        .expect("floats")
        .nth(5)
        .expect("it has row 5");
    assert_eq!(row[8], f32::INFINITY);
}

/// Here the original leaves the missing row at the edge as it is, even if it is combed. So
/// the first and last rows are left out.
#[test]
fn combs_alone_equal_the_original() {
    let clip = patchy_clip(SampleFormat::U8, PlaneLayout::Yuv420, 24);
    let mut settings = TdeintSettings::default();
    settings.detects_motion = false;
    settings.comb_threshold = Some(6.0);
    let made = clip.tdeint(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    let mut bytes = Vec::new();
    for n in 0..made.info().frame_count {
        let frame = common::rendered(&made, n);
        for plane in 0..3 {
            let rows: Vec<&[u8]> = frame.rows(plane).expect("bytes").collect();
            for row in &rows[1..rows.len() - 1] {
                bytes.extend_from_slice(row);
            }
        }
    }
    assert_eq!(revontulet_testkit::crc_32(&bytes), 0x360e_99cd);
}

#[test]
fn all_formats_are_the_same_on_the_gpu() {
    for sample in [SampleFormat::U10, SampleFormat::U16, SampleFormat::F32] {
        for layout in [
            PlaneLayout::Grey,
            PlaneLayout::Yuv420,
            PlaneLayout::Yuv422,
            PlaneLayout::Yuv444,
            PlaneLayout::Rgb,
        ] {
            let clip = patchy_clip(sample, layout, 9);
            for comb_metric in [CombMetric::Shape, CombMetric::Product] {
                let mut settings = TdeintSettings::default();
                settings.comb_threshold = Some(4.0);
                settings.comb_metric = comb_metric;
                settings.widened_by = 2;
                let made = clip.clone().tdeint(&settings).expect("valid");
                // Two ways to round the cubic guess of floats.
                let is_float = sample == SampleFormat::F32;
                revontulet_testkit::check_gpu(&made, if is_float { 1e-6 } else { 0.0 });
            }
        }
    }
}

/// 16 bits give what 8 bits do, but for rounding.
#[test]
fn more_bits_give_the_same_picture() {
    let made = |sample| {
        let clip = patchy_clip(sample, PlaneLayout::Yuv420, 12);
        clip.tdeint(&TdeintSettings::default()).expect("valid")
    };
    let (bytes, words) = (made(SampleFormat::U8), made(SampleFormat::U16));
    let mut different = 0;
    for n in 0..bytes.info().frame_count {
        let (bytes, words) = (common::rendered(&bytes, n), common::rendered(&words, n));
        let words = words.rows::<u16>(0).expect("16 bits");
        for (bytes, words) in bytes.rows::<u8>(0).expect("bytes").zip(words) {
            for (&byte, &word) in bytes.iter().zip(words) {
                let distance = f32::from(byte) - f32::from(word) / 256.0;
                different += usize::from(distance.abs() > 0.51);
            }
        }
    }
    // Contrasts are rounded too, so a few samples come from elsewhere.
    let all = SIZE.0 * SIZE.1 * bytes.info().frame_count;
    assert!(different * 50 < all, "{different} of {all} differ");
}

#[test]
fn small_frames_and_short_clips_work() {
    for (width, height) in [(1, 1), (2, 2), (3, 5), (17, 3), (6, 14), (40, 9)] {
        let is_even = width % 2 == 0 && height % 2 == 0;
        let layout = if is_even {
            PlaneLayout::Yuv420
        } else {
            PlaneLayout::Grey
        };
        let shape = FrameShape::new(SampleFormat::U8, layout, width, height);
        for frames in [1, 2, 3, 8] {
            let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
            let properties = stated(FieldOrder::BottomFirst);
            let clip = revontulet_testkit::painted_clip(info, properties, patchy);
            let mut settings = TdeintSettings::default();
            settings.widened_by = 1;
            settings.length = 6;
            let made = clip.tdeint(&settings).expect("valid");
            assert_eq!(made.info().frame_count, 2 * frames);
            revontulet_testkit::check_gpu(&made, 0.0);
        }
    }
}

/// What moves comes from the guide, and nothing else does.
#[test]
fn moving_samples_come_from_the_guide() {
    let clip = patchy_clip(SampleFormat::U8, PlaneLayout::Yuv420, 12);
    let info = ClipInfo::try_new(clip.info().shape(), 24).expect("a valid clip");
    let numbered = |at: Position| at.frame as f32;
    let guide = revontulet_testkit::painted_clip(info, FrameProperties::default(), numbered);
    let mut settings = TdeintSettings::default();
    settings.fallback = Some(guide);
    let made = clip.tdeint(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    // Frame 12 keeps the top field, so the odd rows are filled in.
    let frame = common::rendered(&made, 12);
    let is_new = |sample: &u8| *sample == 12;
    for (plane, (still, moving)) in [(20, 76), (10, 38), (10, 38)].into_iter().enumerate() {
        for (y, row) in frame.rows::<u8>(plane).expect("bytes").enumerate() {
            assert!(!row[..still].iter().any(is_new), "row {y} stands still");
            let moves = row[moving..].iter().all(is_new);
            assert_eq!(moves, y % 2 == 1, "plane {plane}, row {y}");
        }
    }
}

/// Two pictures that stand still, and state different colours. They are not mixed, and
/// both keep all their rows.
#[test]
fn other_colours_do_not_mix() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 24).expect("a valid clip");
    let usual = stated(FieldOrder::TopFirst);
    let mut other = usual.clone();
    other.colour.primaries = ColourPrimaries::Bt2020;
    // The difference is within all thresholds.
    let paint = |at: Position| (at.frame / 12 + 10 * (1 + at.y % 2)) as f32;
    let clip = revontulet_testkit::painted_clip(info, usual.clone(), paint);
    let stated = [vec![usual; 12], vec![other; 12]].concat();
    let clip = properties::with_properties(clip, stated);
    let made = clip.tdeint(&TdeintSettings::default()).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    for n in 0..48 {
        let frame = common::rendered(&made, n);
        let second = u8::from(n >= 24);
        for (y, row) in frame.rows::<u8>(0).expect("bytes").enumerate() {
            let own = if y % 2 == 0 { 10 } else { 20 } + second;
            // Near the change and the ends too few fields are known. There a row is
            // like those beside it.
            let guess = 30 + 2 * second - own;
            assert!(
                row.iter().all(|&sample| sample == own || sample == guess),
                "frame {n}"
            );
            if [12, 36].contains(&n) {
                assert!(
                    row.iter().all(|&sample| sample == own),
                    "frame {n} lost a row"
                );
            }
        }
    }
}

#[test]
fn frames_get_their_times_and_order() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 8);
    let mut info = ClipInfo::try_new(shape, 4).expect("a valid clip");
    info.frame_rate = Some(Rational::new(25, 1));
    let mut properties = stated(FieldOrder::TopFirst);
    properties.timestamp = Some(Rational::new(1, 1));
    let clip = revontulet_testkit::painted_clip(info.clone(), properties, patchy);
    let made = clip.tdeint(&TdeintSettings::default()).expect("valid");
    assert_eq!(made.info().frame_rate, Some(Rational::new(50, 1)));
    let found = common::rendered(&made, 1);
    assert_eq!(found.properties().field_order, FieldOrder::Progressive);
    assert_eq!(found.properties().timestamp, Some(Rational::new(51, 50)));

    // Progressive frames stay as they are.
    let clip = revontulet_testkit::painted_clip(info, stated(FieldOrder::Progressive), patchy);
    let mut settings = TdeintSettings::default();
    settings.both_fields = false;
    let made = clip.clone().tdeint(&settings).expect("valid");
    revontulet_testkit::check_gpu(&made, 0.0);
    assert!(common::raw(&made) == common::raw(&clip), "a frame changed");
}

/// A wrong setting, and the name of the argument that the error gives.
type Wrong = (fn(&mut TdeintSettings), &'static str);

#[test]
fn wrong_settings_are_refused() {
    let clip = patchy_clip(SampleFormat::U8, PlaneLayout::Grey, 4);
    let wrong: [Wrong; 10] = [
        (|with| with.length = 5, "length"),
        (|with| with.length = 17, "length"),
        (|with| with.still_neighbours = 9, "still_neighbours"),
        (|with| with.widened_by = 65, "widened_by"),
        (|with| with.noise = -1.0, "noise"),
        (|with| with.min_threshold = 256.0, "min_threshold"),
        (|with| with.max_threshold = f32::NAN, "max_threshold"),
        (|with| with.comb_threshold = Some(-1.0), "comb_threshold"),
        (|with| with.order = FieldOrder::Progressive, "order"),
        (
            |with| with.fallback = Some(patchy_clip(SampleFormat::U8, PlaneLayout::Grey, 4)),
            "fallback",
        ),
    ];
    for (change, name) in wrong {
        let mut settings = TdeintSettings::default();
        change(&mut settings);
        let error = clip.clone().tdeint(&settings).expect_err(name);
        let Error::InvalidArgument { argument, .. } = error else {
            panic!("{name}: {error}");
        };
        assert_eq!(argument, name);
    }
}

//! XPSNR against the filter of FFmpeg.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PictureType;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_quality::QualityExt;
use revontulet_testkit::Position;

/// Which of the two clips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    Original,
    Changed,
}

const FRAMES: usize = 3;

/// The results of a frame, for Y, U and V.
type Expected = [f32; 3];

/// A picture with flat and detailed regions, some of which move.
fn sample(version: Version, at: Position, bits: u32) -> f32 {
    let Position { frame, plane, x, y } = at;
    let region = (x / 50 + y / 40) % 4;
    let slope = (x + 2 * y + 30 * plane + frame * region) % 120;
    let detail = (x * x + 3 * y * y + x * y + 17 * frame * region) % 31 * region / 2;
    let mut sample = 40 + slope + detail;
    if version == Version::Changed {
        let most = 5 + 4 * ((x / 70 + plane) % 3);
        sample = sample + (x * 7919 + y * 104_729 + x * y * 13 + 31 * frame) % most - 3;
    }
    let finer = 1 << (bits - 8);
    (sample * finer + (x + y) % finer) as f32
}

fn info(sample: SampleFormat, layout: PlaneLayout, size: [usize; 2], rate: i64) -> ClipInfo {
    let shape = FrameShape::new(sample, layout, size[0], size[1]);
    let mut info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    info.frame_rate = Some(Rational::new(rate, 1));
    info
}

/// The changed clip and the original.
fn clips(info: &ClipInfo) -> [Clip; 2] {
    let bits = match info.sample {
        SampleFormat::U10 => 10,
        SampleFormat::U12 => 12,
        SampleFormat::U16 => 16,
        _ => 8,
    };
    [Version::Changed, Version::Original].map(|version| {
        let paint = move |at| sample(version, at, bits);
        revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
    })
}

fn compared([clip, original]: [Clip; 2]) -> Clip {
    clip.xpsnr(original).expect("valid")
}

/// The results of all frames, which are the same on the CPU and the GPU.
fn results(compared: &Clip) -> Vec<Vec<f32>> {
    revontulet_testkit::check_gpu(compared, 0.0005);
    let frames = revontulet_testkit::render_all(compared).expect("it renders");
    let result = |frame: &revontulet_api::Frame, plane| {
        let mut rows = frame.rows::<f32>(plane).expect("floats");
        rows.next().expect("a row")[0]
    };
    let planes = compared.info().plane_count();
    let frames = frames.iter();
    let results = frames.map(|frame| (0..planes).map(|plane| result(frame, plane)).collect());
    results.collect()
}

fn check(info: &ClipInfo, expected: [Expected; FRAMES]) {
    let found = results(&compared(clips(info)));
    for (number, (found, expected)) in found.iter().zip(&expected).enumerate() {
        for (plane, (found, expected)) in found.iter().zip(expected).enumerate() {
            assert!(
                (found - expected).abs() < 0.0006,
                "{info:?}, frame {number}, plane {plane}: {found}, and not {expected}"
            );
        }
    }
}

/// Here blocks weigh no more than their neighbours.
#[test]
fn small_pictures_are_measured_as_by_the_original() {
    check(
        &info(SampleFormat::U8, PlaneLayout::Yuv420, [333, 240], 24),
        [
            [41.3954, 39.5543, 40.2601],
            [32.0287, 29.9373, 30.2573],
            [31.3688, 29.6089, 30.0672],
        ],
    );
    check(
        &info(SampleFormat::U10, PlaneLayout::Yuv444, [150, 111], 60),
        [
            [40.9678, 37.5450, 38.1745],
            [41.9803, 38.0387, 38.1357],
            [29.3308, 26.5002, 25.8397],
        ],
    );
}

/// The last blocks have one row or column, and so nothing that shows details.
#[test]
fn narrow_blocks_are_measured_as_by_the_original() {
    check(
        &info(SampleFormat::U8, PlaneLayout::Yuv420, [65, 49], 24),
        [
            [34.4652, 27.6328, 22.9613],
            [26.5847, 22.1611, 16.8113],
            [24.7112, 21.2293, 16.8390],
        ],
    );
}

/// The largest pictures of their kind.
#[test]
fn sizes_at_the_limits_are_measured_as_by_the_original() {
    let small = info(SampleFormat::U8, PlaneLayout::Grey, [640, 480], 24);
    check(&small, [[42.1786; 3], [36.0399; 3], [35.6505; 3]]);
    let medium = info(SampleFormat::U8, PlaneLayout::Grey, [2048, 1152], 24);
    check(&medium, [[44.4820; 3], [40.2633; 3], [39.7201; 3]]);
}

/// The original rounds the weighed errors to whole numbers.
#[test]
fn hardly_any_errors_count_as_none() {
    let info = info(SampleFormat::U8, PlaneLayout::Grey, [700, 500], 24);
    let paint = |error: usize| {
        let paint = move |at: Position| {
            let is_wrong = (at.x, at.y) == (100, 100);
            ((at.x + at.y) % 2 * 200 + error * usize::from(is_wrong)) as f32
        };
        revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
    };
    let result = |error| results(&paint(error).xpsnr(paint(0)).expect("valid"))[1][0];
    assert_eq!(result(1), f32::INFINITY, "less than half");
    assert!(result(10).is_finite(), "more than half");
}

#[test]
fn pictures_are_measured_as_by_the_original() {
    check(
        &info(SampleFormat::U10, PlaneLayout::Yuv422, [700, 500], 24),
        [
            [42.5778, 41.5641, 42.0690],
            [36.5464, 35.3625, 35.2073],
            [35.9386, 34.9598, 34.8821],
        ],
    );
    check(
        &info(SampleFormat::U12, PlaneLayout::Yuv420, [700, 500], 60),
        [
            [42.5760, 41.5647, 42.0680],
            [43.0000, 42.0107, 42.2923],
            [36.1227, 35.0888, 34.9606],
        ],
    );
    let grey = info(SampleFormat::U8, PlaneLayout::Grey, [690, 500], 24);
    check(&grey, [[42.4617; 3], [36.2808; 3], [35.6677; 3]]);
}

/// The last blocks of each row are 8 samples wide, which FFmpeg measures in another way.
#[test]
fn large_pictures_are_measured_as_by_the_original() {
    check(
        &info(SampleFormat::U8, PlaneLayout::Yuv420, [2184, 1100], 24),
        [
            [44.0885, 44.0078, 43.8218],
            [38.2953, 38.2306, 37.8239],
            [38.0169, 37.9507, 37.6367],
        ],
    );
    let wider = info(SampleFormat::U8, PlaneLayout::Grey, [2192, 1100], 24);
    check(&wider, [[44.0979; 3], [38.3676; 3], [38.1013; 3]]);
    let grey = info(SampleFormat::U10, PlaneLayout::Grey, [2184, 1100], 60);
    check(&grey, [[44.1318; 3], [44.5445; 3], [38.2616; 3]]);
}

/// FFmpeg cannot measure such pictures. These are plain PSNRs, by their definition.
#[test]
fn tiny_pictures_have_the_plain_psnr() {
    for (size, expected) in [
        ([12, 10], [44.151_404, 38.263_09, 34.564_174]),
        ([41, 26], [44.251_965, 38.097_523, 34.513_526]),
    ] {
        let info = info(SampleFormat::U8, PlaneLayout::Yuv420, size, 24);
        let found = &results(&compared(clips(&info)))[0];
        for (found, expected) in found.iter().zip(expected) {
            assert!((found - expected).abs() < 0.0006, "{size:?}: {found}");
        }
    }
    let least = info(SampleFormat::U8, PlaneLayout::Yuv420, [1, 1], 24);
    assert_eq!(
        results(&compared(clips(&least))).len(),
        FRAMES,
        "one sample"
    );
    let flat = info(SampleFormat::U8, PlaneLayout::Yuv420, [3000, 1], 24);
    assert_eq!(results(&compared(clips(&flat))).len(), FRAMES, "one row");
}

/// Flat pictures weigh the most, by a number that depends on the size alone. FFmpeg takes bright
/// samples of 16 bits for negative ones.
#[test]
fn bright_samples_of_16_bits_are_no_negative_ones() {
    let info = info(SampleFormat::U16, PlaneLayout::Grey, [700, 500], 24);
    let flat = |sample: f32| {
        let properties = FrameProperties::default();
        revontulet_testkit::painted_clip(info.clone(), properties, move |_| sample)
    };
    let found = results(&flat(65_000.0).xpsnr(flat(300.0)).expect("valid"));
    // The mean weight for 16 bits, by the least activity, which is 2^10.
    let share: f64 = 700.0 * 500.0 / (3840.0 * 2160.0);
    let weight = (16.0 * f64::from(1 << 23) / share.sqrt()).sqrt() / 1024.0;
    let expected = 10.0 * (65_535.0_f64.powi(2) / (64_700.0_f64.powi(2) * weight)).log10();
    let difference = (f64::from(found[1][0]) - expected).abs();
    assert!(difference < 0.0006, "{}, and not {expected}", found[1][0]);
}

#[test]
fn equal_pictures_are_infinitely_near() {
    for size in [[12, 10], [700, 500]] {
        let info = info(SampleFormat::U8, PlaneLayout::Yuv420, size, 24);
        let [_, original] = clips(&info);
        let measured = original.clone().xpsnr(original).expect("valid");
        let frames = revontulet_testkit::render_all(&measured).expect("it renders");
        for frame in &frames {
            for plane in 0..3 {
                let mut rows = frame.rows::<f32>(plane).expect("floats");
                assert_eq!(rows.next(), Some(&[f32::INFINITY][..]), "{size:?}, {plane}");
            }
        }
        revontulet_testkit::check_gpu(&measured, 0.0);
    }
}

/// Only the original can say what is hard to see.
#[test]
fn details_of_the_original_count() {
    let info = info(SampleFormat::U8, PlaneLayout::Grey, [700, 500], 24);
    let paint = |amount: usize| {
        let paint = move |at: Position| (100 + (at.x * 7 + at.y * 5) % 11 * amount) as f32;
        revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
    };
    let (flat, detailed) = (paint(0), paint(5));
    let lost = results(&flat.clone().xpsnr(detailed.clone()).expect("valid"))[1][0];
    let added = results(&detailed.xpsnr(flat).expect("valid"))[1][0];
    assert!(lost > added + 6.0, "lost {lost}, added {added}");
}

/// Without a frame rate, clips count as slow ones.
#[test]
fn clips_may_state_no_frame_rate() {
    let mut info = info(SampleFormat::U8, PlaneLayout::Grey, [700, 500], 31);
    let slow = results(&compared(clips(&info)));
    info.frame_rate = None;
    assert_eq!(results(&compared(clips(&info))), slow, "no rate");
    info.frame_rate = Some(Rational::new(320, 10));
    assert_ne!(
        results(&compared(clips(&info))),
        slow,
        "32 frames per second"
    );
}

#[test]
fn a_result_has_the_time_of_its_frame() {
    let mut expected = FrameProperties::default();
    expected.timestamp = Some(Rational::new(3, 1));
    expected.duration = Some(Rational::new(1, 24));
    let mut properties = expected.clone();
    properties.picture_type = Some(PictureType::Intra);
    let info = info(SampleFormat::U8, PlaneLayout::Yuv420, [64, 48], 24);
    let [_, original] = clips(&info);
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 100.0);
    let measured = clip.xpsnr(original).expect("valid");
    let frame = revontulet_testkit::render_frame(&measured, 1).expect("it renders");
    assert_eq!(
        *frame.properties(),
        expected,
        "the result is more than a number"
    );
    revontulet_testkit::check_gpu(&measured, 0.0005);
}

#[test]
fn clips_that_cannot_be_compared_are_refused() {
    let valid = info(SampleFormat::U8, PlaneLayout::Yuv420, [64, 48], 24);
    let refusal = |clip: &ClipInfo, original: &ClipInfo| {
        let [clip, _] = clips(clip);
        let [_, original] = clips(original);
        clip.xpsnr(original).expect_err("refused").to_string()
    };
    let floats = info(SampleFormat::F32, PlaneLayout::Yuv420, [64, 48], 24);
    let rgb = info(SampleFormat::U8, PlaneLayout::Rgb, [64, 48], 24);
    let larger = info(SampleFormat::U8, PlaneLayout::Yuv420, [66, 48], 24);
    let mut shorter = valid.clone();
    shorter.frame_count = 2;
    for (clip, original, part) in [
        (&floats, &floats, "whole numbers"),
        (&rgb, &rgb, "has to be YUV or grey"),
        (&valid, &larger, "but the clip has"),
        (&valid, &shorter, "it has 2 frames"),
    ] {
        let refusal = refusal(clip, original);
        assert!(refusal.contains(part), "{part}: {refusal}");
    }
}

#[test]
fn interlaced_frames_are_refused() {
    let info = info(SampleFormat::U8, PlaneLayout::Yuv420, [64, 48], 24);
    let [_, sound] = clips(&info);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::BottomFirst;
    let interlaced = revontulet_testkit::painted_clip(info, properties, |_| 100.0);
    for (clip, original) in [(&interlaced, &sound), (&sound, &interlaced)] {
        let measured = clip.clone().xpsnr(original.clone()).expect("valid");
        let refusal = revontulet_testkit::render_frame(&measured, 1).expect_err("refused");
        assert!(refusal.to_string().contains("interlaced"), "{refusal}");
        revontulet_testkit::check_gpu_refuses(&measured, 1, "interlaced");
    }
}

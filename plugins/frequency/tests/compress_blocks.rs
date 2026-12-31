//! `compress_blocks` against the pictures that `Compress` of vapoursynth-zip makes.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_frequency::BlockCodec;
use revontulet_frequency::CompressBlocksSettings;
use revontulet_frequency::FrequencyExt;
use revontulet_testkit::Position;

/// No whole number of blocks.
const WIDTH: usize = 45;
const HEIGHT: usize = 29;

/// What the original makes: for each of `codecs`, the planes of all frames.
const MADE: &[u8] = include_bytes!("data/compress_blocks.u8");

fn codecs() -> [BlockCodec; 8] {
    [
        BlockCodec::mpeg2(8),
        BlockCodec::mpeg2_with_mean_bits(31, 9),
        BlockCodec::mpeg2_with_mean_bits(1, 11),
        BlockCodec::mpeg2_with_mean_bits(5, 10),
        BlockCodec::jpeg(30),
        BlockCodec::jpeg(1),
        BlockCodec::jpeg(100),
        BlockCodec::jpeg(83),
    ]
}

/// Rows of blocks in which rare cases of rounding matter: in the last transform, and in the shorter
/// way for rows with only a mean.
const ROWS: [[u8; 8]; 4] = [
    [204, 249, 196, 218, 255, 220, 229, 247],
    [236, 195, 184, 212, 215, 207, 242, 255],
    [86, 109, 0, 44, 78, 85, 45, 4],
    [251, 235, 255, 224, 231, 255, 221, 212],
];

/// How many steps of the format one step of 8-bit video is.
fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

/// A slope with an edge and noise, the strongest noise there can be, and blocks of `ROWS`. In 8
/// bits.
fn picture(at: Position) -> f32 {
    if at.frame == 2 {
        return ROWS[at.x / 8 % 4][at.y % 8].into();
    }
    let mut state = at.x * 7919 + (at.y + 100 * at.frame + 1000 * at.plane) * 104_729 + 17;
    for shift in [15, 13] {
        state = ((state ^ (state >> shift)) * 0x2c1b_3c6d) & 0xffff_ffff;
    }
    let noise = state >> 16;
    if at.frame == 1 {
        return (noise % 2 * 255) as f32;
    }
    let edge = if at.x + at.y > 40 { 60 } else { 0 };
    (40 + at.x * 3 + noise % 24 + edge).min(255) as f32
}

fn clip(sample: SampleFormat, layout: PlaneLayout, size: (usize, usize)) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, size.0, size.1), 3);
    let paint = move |at: Position| {
        let middle = if at.plane > 0 && sample == SampleFormat::F32 {
            128.0
        } else {
            0.0
        };
        (picture(at) - middle) * self::step(sample)
    };
    let info = info.expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn compressed(clip: Clip, codec: BlockCodec) -> Clip {
    let mut settings = CompressBlocksSettings::default();
    settings.codec = codec;
    clip.compress_blocks(&settings).expect("valid settings")
}

/// All samples of a plane in steps of 8-bit video.
fn samples(clip: &Clip, frame: usize, plane: usize) -> Vec<f32> {
    let sample = clip.info().sample;
    let step = self::step(sample);
    let frame = revontulet_testkit::render_frame(clip, frame).expect("it renders");
    match sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&at| f32::from(at)).collect()
        }
        SampleFormat::F32 => {
            let middle = if plane > 0 { 128.0 } else { 0.0 };
            let rows = frame.rows::<f32>(plane).expect("floats");
            rows.flatten().map(|at| at / step + middle).collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            rows.flatten().map(|&at| f32::from(at) / step).collect()
        }
    }
}

#[test]
fn every_format_equals_the_original() {
    let planes = MADE.chunks(WIDTH * HEIGHT);
    assert_eq!(planes.len(), codecs().len() * 9, "all pictures are there");
    let planes: Vec<&[u8]> = planes.collect();
    for (codec, expected) in codecs().into_iter().zip(planes.chunks(9)) {
        for sample in [
            SampleFormat::U8,
            SampleFormat::U10,
            SampleFormat::U16,
            SampleFormat::F32,
        ] {
            let source = clip(sample, PlaneLayout::Yuv444, (WIDTH, HEIGHT));
            let made = compressed(source, codec);
            for (number, expected) in expected.iter().enumerate() {
                let found = samples(&made, number / 3, number % 3);
                assert_eq!(found.len(), expected.len(), "all samples are there");
                for (at, (found, &expected)) in found.iter().zip(*expected).enumerate() {
                    let distance = (found - f32::from(expected)).abs();
                    let (x, y) = (at % WIDTH, at / WIDTH);
                    assert!(
                        distance < 1e-4,
                        "{codec:?}, {sample:?}, picture {number}, {x}, {y}: {found}, {expected}"
                    );
                }
            }
            let tolerance = if sample == SampleFormat::F32 {
                1e-6
            } else {
                0.0
            };
            revontulet_testkit::check_gpu(&made, tolerance);
        }
    }
}

#[test]
fn small_and_halved_planes_work() {
    for size in [(1, 1), (2, 34), (17, 7), (8, 8)] {
        let source = clip(SampleFormat::U8, PlaneLayout::Grey, size);
        for codec in codecs() {
            revontulet_testkit::check_gpu(&compressed(source.clone(), codec), 0.0);
        }
    }
    let source = clip(SampleFormat::U10, PlaneLayout::Yuv420, (50, 38));
    revontulet_testkit::check_gpu(&compressed(source, BlockCodec::jpeg(20)), 0.0);
}

/// Numbers between two steps of 8 bits are rounded first, and those out of range are cut off.
#[test]
fn fine_steps_are_rounded_first() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 8);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        [100.4 / 255.0, -3.0, 7.0][at.x / 8]
    });
    let made = compressed(clip, BlockCodec::jpeg(100));
    for (at, sample) in samples(&made, 0, 0).iter().enumerate() {
        let expected = [100.0, 0.0, 255.0][at % 24 / 8];
        assert!((sample - expected).abs() < 1e-4, "{at}: {sample}");
    }
    revontulet_testkit::check_gpu(&made, 1e-6);
}

#[test]
fn planes_can_be_left_alone() {
    let source = clip(SampleFormat::U8, PlaneLayout::Yuv444, (WIDTH, HEIGHT));
    let all = compressed(source.clone(), BlockCodec::mpeg2(8));
    let mut settings = CompressBlocksSettings::default();
    settings.planes = [false, true, false];
    let made = source.clone().compress_blocks(&settings).expect("valid");
    for (plane, like) in [&source, &all, &source].into_iter().enumerate() {
        let is_same = samples(&made, 0, plane) == samples(like, 0, plane);
        assert!(is_same, "plane {plane}");
    }
    revontulet_testkit::check_gpu(&made, 0.0);
}

#[test]
fn wrong_settings_are_refused() {
    for (codec, argument) in [
        (BlockCodec::mpeg2(0), "scale"),
        (BlockCodec::mpeg2(32), "scale"),
        (BlockCodec::mpeg2_with_mean_bits(8, 7), "mean_bits"),
        (BlockCodec::mpeg2_with_mean_bits(8, 12), "mean_bits"),
        (BlockCodec::jpeg(0), "quality"),
        (BlockCodec::jpeg(101), "quality"),
    ] {
        let mut settings = CompressBlocksSettings::default();
        settings.codec = codec;
        let made = clip(SampleFormat::U8, PlaneLayout::Grey, (16, 16)).compress_blocks(&settings);
        let error = made.expect_err("a wrong setting").to_string();
        assert!(error.contains(argument), "{error}");
    }
    let made = clip(SampleFormat::U8, PlaneLayout::Rgb, (16, 16))
        .compress_blocks(&CompressBlocksSettings::default());
    let error = made.expect_err("RGB");
    assert!(matches!(error, Error::UnsupportedLayout { .. }), "{error}");
}

#[test]
fn interlaced_frames_are_refused() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 100.0);
    let made = compressed(clip, BlockCodec::mpeg2(8));
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("it is interlaced");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 0, "interlaced");
}

#[test]
fn what_is_no_number_is_taken_for_0() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 24, 8);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        [f32::NAN, f32::INFINITY, f32::NEG_INFINITY][at.x / 8]
    });
    let made = compressed(clip, BlockCodec::jpeg(100));
    for (at, sample) in samples(&made, 0, 0).iter().enumerate() {
        let expected = [0.0, 255.0, 0.0][at % 24 / 8];
        assert!((sample - expected).abs() < 1e-4, "{at}: {sample}");
    }
    revontulet_testkit::check_gpu(&made, 1e-6);
}

//! `temporal_smooth` against results of zsmooth's `TTempSmooth`, which are in `data`.

mod stated;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_smooth::SmoothExt;
use revontulet_smooth::TemporalSmoothSettings;

const WIDTH: usize = 48;
const HEIGHT: usize = 32;
const FRAMES: usize = 7;

/// The frame that was compared. It has 3 to each side.
const MIDDLE: usize = 3;

/// A slope and a moving bar, with noise, in 16 bits. All planes have the same samples.
const SOURCE: &[u8] = include_bytes!("data/temporal_src.u16");

/// The same with less noise.
const GUIDE: &[u8] = include_bytes!("data/temporal_guide.u16");

fn clip(samples: &'static [u8], sample: SampleFormat, frames: usize) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Yuv444, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
    let bits = if sample == SampleFormat::U16 { 0 } else { 8 };
    let (samples, _) = samples.as_chunks::<2>();
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let sample = samples[(at.frame * HEIGHT + at.y) * WIDTH + at.x];
        f32::from(u16::from_le_bytes(sample) >> bits)
    })
}

fn plain(samples: &'static [u8], sample: SampleFormat) -> Clip {
    clip(samples, sample, FRAMES)
}

/// The samples of all planes.
fn samples(clip: &Clip, n: usize) -> Vec<u16> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    let mut samples = Vec::new();
    for plane in 0..clip.info().plane_count() {
        if clip.info().sample == SampleFormat::U8 {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            samples.extend(rows.flatten().map(|at| u16::from(*at)));
        } else {
            samples.extend(frame.rows::<u16>(plane).expect("16 bits").flatten());
        }
    }
    samples
}

/// Other settings than the usual ones, which weigh frames and differences in other ways.
fn changed() -> TemporalSmoothSettings {
    let mut settings = TemporalSmoothSettings::default();
    settings.frames = 2;
    settings.threshold = 12;
    settings.free = 3;
    settings.chroma_threshold = 8;
    settings.chroma_free = 1;
    settings.full_weight_frames = 1;
    settings
}

struct Expected {
    settings: TemporalSmoothSettings,
    is_guided: bool,
    in_8_bits: &'static [u8],
    in_16_bits: &'static [u8],
}

/// The same settings with a guide.
fn with_guide(guide: Clip, settings: &TemporalSmoothSettings) -> TemporalSmoothSettings {
    let mut settings = settings.clone();
    settings.guide = Some(guide);
    settings
}

#[test]
fn it_equals_the_original() {
    let usual = TemporalSmoothSettings::default();
    let all = [
        Expected {
            settings: usual.clone(),
            is_guided: false,
            in_8_bits: include_bytes!("data/temporal_default.u8"),
            in_16_bits: include_bytes!("data/temporal_default.u16"),
        },
        Expected {
            settings: usual,
            is_guided: true,
            in_8_bits: include_bytes!("data/temporal_default_guided.u8"),
            in_16_bits: include_bytes!("data/temporal_default_guided.u16"),
        },
        Expected {
            settings: changed(),
            is_guided: false,
            in_8_bits: include_bytes!("data/temporal_changed.u8"),
            in_16_bits: include_bytes!("data/temporal_changed.u16"),
        },
        Expected {
            settings: changed(),
            is_guided: true,
            in_8_bits: include_bytes!("data/temporal_changed_guided.u8"),
            in_16_bits: include_bytes!("data/temporal_changed_guided.u16"),
        },
    ];
    for expected in all {
        let (pairs, _) = expected.in_16_bits.as_chunks::<2>();
        let in_16_bits: Vec<_> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        let in_8_bits = expected.in_8_bits.iter().map(|at| u16::from(*at)).collect();
        for (sample, numbers) in [
            (SampleFormat::U8, in_8_bits),
            (SampleFormat::U16, in_16_bits),
        ] {
            let source = plain(SOURCE, sample);
            let made = if expected.is_guided {
                source.temporal_smooth(&with_guide(plain(GUIDE, sample), &expected.settings))
            } else {
                source.temporal_smooth(&expected.settings)
            };
            let made = made.expect("valid settings");
            let found = samples(&made, MIDDLE);
            assert_eq!(found.len(), numbers.len(), "three planes");
            for (n, (found, expected)) in found.iter().zip(&numbers).enumerate() {
                // Sums of floats are rounded in another order.
                let is_equal = found.abs_diff(*expected) <= 1;
                assert!(is_equal, "{sample:?}, {n}: {found}, {expected}");
            }
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }
}

/// Also at the ends of the clip, where the current frame takes the place of missing ones.
#[test]
fn a_clip_can_guide_itself() {
    let source = plain(SOURCE, SampleFormat::U8);
    let settings = changed();
    let plain = source.clone().temporal_smooth(&settings).expect("valid");
    let guided = source
        .clone()
        .temporal_smooth(&with_guide(source, &settings));
    let guided = guided.expect("valid");
    for n in 0..FRAMES {
        assert_eq!(samples(&plain, n), samples(&guided, n), "frame {n}");
    }
}

fn other_colours() -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.colour.matrix = MatrixCoefficients::Bt709;
    properties
}

/// Frames of other colours are not used, whether they are of the clip or of the guide.
#[test]
fn a_guide_can_change_its_colours_with_the_clip() {
    let changing = |samples| {
        let mut properties = vec![FrameProperties::default(); 4];
        properties.resize(FRAMES, other_colours());
        stated::stated(plain(samples, SampleFormat::U8), properties)
    };
    let settings = changed();
    let made = changing(SOURCE).temporal_smooth(&with_guide(changing(GUIDE), &settings));
    let made = made.expect("valid");
    let short = |samples| clip(samples, SampleFormat::U8, 4);
    let alone = short(SOURCE).temporal_smooth(&with_guide(short(GUIDE), &settings));
    let alone = alone.expect("valid");
    assert_eq!(
        samples(&made, 3),
        samples(&alone, 3),
        "the last of its colours"
    );
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// The current frame stands in for one of other colours. So the frame beyond that still counts, as
/// nothing differs in the guide.
#[test]
fn frames_beyond_one_of_other_colours_count() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 5).expect("a valid clip");
    let made = |value: fn(usize) -> f32| {
        let clip =
            revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), move |at| {
                value(at.frame)
            });
        let properties = [0, 1, 0, 1, 0].map(|other| match other {
            0 => FrameProperties::default(),
            _ => other_colours(),
        });
        stated::stated(clip, properties.to_vec())
    };
    let mut settings = TemporalSmoothSettings::default();
    settings.frames = 2;
    settings.full_weight_frames = 3;
    let clip = made(|frame| 100.0 + 5.0 * frame as f32 * frame as f32);
    let smooth = clip.temporal_smooth(&with_guide(made(|_| 0.0), &settings));
    let smooth = smooth.expect("valid");
    // Frames 0, 2 and 4 are 100, 120 and 180.
    let expected = (100 + 3 * 120 + 180) / 5;
    let found = samples(&smooth, 2);
    assert!(
        found.iter().all(|&at| at == expected),
        "{expected}: {found:?}"
    );
    revontulet_testkit::check_gpu(&smooth, 1.0);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let source = || plain(SOURCE, SampleFormat::U8);
    let mut settings = TemporalSmoothSettings::default();
    let short = clip(GUIDE, SampleFormat::U8, 3);
    for guide in [short, plain(GUIDE, SampleFormat::U16)] {
        let error = source().temporal_smooth(&with_guide(guide, &settings));
        let error = error.expect_err("it does not fit").to_string();
        assert!(error.contains("guide"), "{error}");
    }
    let guide = plain(GUIDE, SampleFormat::U8);
    let guide = stated::stated(guide, vec![other_colours(); FRAMES]);
    let made = source().temporal_smooth(&with_guide(guide, &settings));
    let error = revontulet_testkit::render_frame(&made.expect("valid"), 0);
    let error = error.expect_err("other colours").to_string();
    assert!(error.contains("guide"), "{error}");
    // Only the guide has other colours, in a frame next to this one.
    let mut properties = vec![FrameProperties::default(); FRAMES];
    properties[4] = other_colours();
    let guide = stated::stated(plain(GUIDE, SampleFormat::U8), properties);
    let made = source().temporal_smooth(&with_guide(guide, &settings));
    let made = made.expect("valid");
    let error = revontulet_testkit::render_frame(&made, 3).expect_err("one does not fit");
    assert!(error.to_string().contains("different colours"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 3, "different colours");
    for radius in [0, 4] {
        settings.frames = radius;
        let error = source().temporal_smooth(&with_guide(source(), &settings));
        let error = error.expect_err("out of range").to_string();
        assert!(error.contains("from 1 to 3"), "{error}");
    }
}

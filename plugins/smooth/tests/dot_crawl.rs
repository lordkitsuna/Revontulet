//! `remove_dot_crawl` against what Checkmate of vszip makes of the third one of five frames.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_smooth::DotCrawlSettings;
use revontulet_smooth::SmoothExt;

type Change = fn(&mut DotCrawlSettings);

const WIDTH: usize = 48;
const HEIGHT: usize = 32;
const SIZE: usize = WIDTH * HEIGHT;
const FRAMES: usize = 5;

/// Bars with dot crawl, a box that moves, and a little noise.
const SOURCE: &[u8] = include_bytes!("data/crawl_src.u8");
/// One picture for each of `CASES`.
const MADE: &[u8] = include_bytes!("data/crawl_made.u8");

const CASES: [Change; 5] = [
    |_| {},
    |settings| (settings.threshold, settings.fade) = (40.0, 30.0),
    |settings| (settings.threshold, settings.fade) = (0.0, 1.0),
    |settings| settings.still_threshold = 10.0,
    |settings| {
        settings.still_threshold = 30.0;
        (settings.threshold, settings.fade) = (30.0, 255.0);
    },
];

fn source(sample: SampleFormat, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| f32::from(most) / 255.0);
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    revontulet_testkit::painted_clip(info, properties, move |at| {
        f32::from(SOURCE[(at.frame * HEIGHT + at.y) * WIDTH + at.x]) * step
    })
}

fn made(clip: Clip, change: Change) -> Clip {
    let mut settings = DotCrawlSettings::default();
    change(&mut settings);
    clip.remove_dot_crawl(&settings).expect("valid settings")
}

#[test]
fn it_equals_the_original_but_for_cut_numbers() {
    assert_eq!(MADE.len(), CASES.len() * SIZE, "all cases");
    for (number, expected) in MADE.as_chunks::<SIZE>().0.iter().enumerate() {
        // Floats show the result before it is rounded.
        let clip = made(
            source(SampleFormat::F32, FieldOrder::Progressive),
            CASES[number],
        );
        let frame = revontulet_testkit::render_frame(&clip, 2).expect("it renders");
        let found = frame.rows::<f32>(0).expect("floats").flatten();
        for (place, (&found, &expected)) in found.zip(expected).enumerate() {
            // The original holds the result to 0 to 255, and cuts it twice.
            let more = (found * 255.0).clamp(0.0, 255.0) - f32::from(expected);
            let is_close = (-0.12..1.6).contains(&more);
            assert!(is_close, "case {number}: {more} more at {place}");
        }
        revontulet_testkit::check_gpu(&clip, 1e-6);
    }
}

#[test]
fn whole_numbers_are_those_of_floats_rounded() {
    for sample in [SampleFormat::U8, SampleFormat::U16] {
        let most = f32::from(sample.max_value().expect("whole numbers"));
        for change in CASES {
            let numbers = |sample| {
                let clip = made(source(sample, FieldOrder::Progressive), change);
                let frame = revontulet_testkit::render_frame(&clip, 2).expect("it renders");
                if sample == SampleFormat::F32 {
                    let rows = frame.rows::<f32>(0).expect("floats").flatten();
                    return rows.map(|&number| number * most).collect();
                }
                let numbers: Vec<f32> = match sample {
                    SampleFormat::U8 => {
                        let rows = frame.rows::<u8>(0).expect("8 bits").flatten();
                        rows.map(|&number| f32::from(number)).collect()
                    }
                    _ => {
                        let rows = frame.rows::<u16>(0).expect("16 bits").flatten();
                        rows.map(|&number| f32::from(number)).collect()
                    }
                };
                revontulet_testkit::check_gpu(&clip, 1.0);
                numbers
            };
            let pairs = numbers(sample).into_iter().zip(numbers(SampleFormat::F32));
            for (found, exact) in pairs {
                let exact = exact.clamp(0.0, most);
                assert!(
                    (found - exact).abs() < 0.52,
                    "{sample:?}: {found}, not {exact}"
                );
            }
        }
    }
}

#[test]
fn colours_and_interlaced_frames_work() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv420, 40, 24);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    // The rows of the two fields have nothing in common.
    let clip = revontulet_testkit::painted_clip(info, properties, |at| {
        if at.y % 2 == 0 { 0.25 } else { -0.25 }
    });
    let clip = made(clip, |settings| settings.still_threshold = 10.0);
    let frame = revontulet_testkit::render_frame(&clip, 2).expect("it renders");
    for plane in 0..3 {
        for (y, row) in frame.rows::<f32>(plane).expect("floats").enumerate() {
            let expected = if y % 2 == 0 { 0.25 } else { -0.25 };
            let is_same = row.iter().all(|number| (number - expected).abs() < 1e-6);
            assert!(is_same, "plane {plane}, row {y}: fields were mixed");
        }
    }
    revontulet_testkit::check_gpu(&clip, 1e-6);
}

/// Frames of one colour each, of which the middle one is 100. Without smoothing in the frame, it
/// stays that unless it is mixed.
#[test]
fn still_scenes_need_all_four_frames_to_be_alike() {
    let made = |numbers: Vec<u8>| {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 8);
        let info = ClipInfo::try_new(shape, numbers.len()).expect("a valid clip");
        let middle = numbers.len() / 2;
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            f32::from(numbers[at.frame])
        });
        let clip = made(clip, |settings| {
            (settings.threshold, settings.fade) = (0.0, 1.0);
            settings.still_threshold = 10.0;
        });
        revontulet_testkit::check_gpu(&clip, 0.0);
        let frame = revontulet_testkit::render_frame(&clip, middle).expect("it renders");
        frame.rows::<u8>(0).expect("8 bits").nth(4).expect("a row")[4]
    };
    for (numbers, expected) in [
        (vec![100, 140, 100, 140, 100], 120),
        (vec![109, 140, 100, 140, 91], 120),
        (vec![110, 140, 100, 140, 100], 100),
        (vec![100, 140, 100, 140, 110], 100),
        (vec![100, 140, 100, 131, 100], 118),
        (vec![100, 140, 100, 130, 100], 100),
        // Frames two away are missing, which is no difference.
        (vec![140, 100, 140], 120),
    ] {
        assert_eq!(made(numbers.clone()), expected, "{numbers:?}");
    }
}

#[test]
fn chroma_is_filtered_unless_told_otherwise() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 40, 24);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        ((at.x * 37 + at.y * 91 + at.frame * 53 + at.plane * 29) % 101) as f32
    });
    for filters_chroma in [false, true] {
        let mut settings = DotCrawlSettings::default();
        settings.filters_chroma = filters_chroma;
        let clip = source
            .clone()
            .remove_dot_crawl(&settings)
            .expect("valid settings");
        let [made, source] = [&clip, &source]
            .map(|clip| revontulet_testkit::render_frame(clip, 2).expect("it renders"));
        let is_same = [0, 1, 2].map(|plane| {
            let rows = made.rows::<u8>(plane).expect("8 bits");
            rows.eq(source.rows::<u8>(plane).expect("8 bits"))
        });
        assert_eq!(is_same, [false, !filters_chroma, !filters_chroma]);
        revontulet_testkit::check_gpu(&clip, 0.0);
    }
}

#[test]
fn settings_out_of_range_are_refused() {
    let changes: [(Change, &str); 4] = [
        (|settings| settings.threshold = -1.0, "invalid threshold"),
        (|settings| settings.fade = 0.5, "invalid fade"),
        (|settings| settings.fade = f32::NAN, "invalid fade"),
        (
            |settings| settings.still_threshold = 256.0,
            "invalid still_threshold",
        ),
    ];
    for (change, part) in changes {
        let mut settings = DotCrawlSettings::default();
        change(&mut settings);
        let clip = source(SampleFormat::U8, FieldOrder::Progressive);
        let error = clip.remove_dot_crawl(&settings).expect_err("out of range");
        assert!(error.to_string().contains(part), "{error}");
    }
}

//! `scene_starts`.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_filters::SampleRead;
use revontulet_scripts::ScriptsExt;
use revontulet_testkit::Position;

/// What frames 0 to 6 have more than the darkest. From 3 to 4 it is 25.5 on average.
const LEVELS: [[f32; 2]; 7] = [
    [40.0, 40.0],
    [42.0, 42.0],
    [90.0, 90.0],
    [64.0, 64.0],
    [89.0, 90.0],
    [90.0, 90.0],
    [10.0, 10.0],
];

/// An interlaced clip that does not state its range, with one level for even columns and one for
/// odd ones.
fn clip(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, 64, 48), LEVELS.len());
    let step = sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let paint = move |at: Position| {
        // Colours change all the time, which does not count.
        let level = if at.plane == 0 {
            LEVELS[at.frame][at.x % 2] + (at.y % 7) as f32
        } else {
            (at.frame * 40) as f32
        };
        level * step
    };
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, paint)
}

/// How much of white each sample of a plane is.
fn shares(frame: &Frame, plane: usize) -> Vec<f32> {
    match frame.shape().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits");
            rows.flatten().map(|&at| f32::from(at) / 255.0).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats");
            // White of U and V in floats is 127/255, and black -128/255.
            let offset = if plane == 0 { 0.0 } else { 128.0 / 255.0 };
            rows.flatten().map(|at| at + offset).collect()
        }
        sample => {
            let most = f32::from(sample.max_value().expect("whole numbers"));
            let rows = frame.rows::<u16>(plane).expect("16 bits");
            rows.flatten().map(|&at| f32::from(at) / most).collect()
        }
    }
}

/// Whether each frame is white, all of them being black or white.
fn starts(clip: Clip, threshold: f32) -> Vec<bool> {
    let made = clip.scene_starts(threshold).expect("a valid threshold");
    let planes = 0..made.info().plane_count();
    revontulet_testkit::check_gpu(&made, 0.0);
    let frames = 0..made.info().frame_count;
    let starts = frames.map(|number| {
        let frame = revontulet_testkit::render_frame(&made, number).expect("it renders");
        let shares: Vec<f32> = planes
            .clone()
            .flat_map(|plane| shares(&frame, plane))
            .collect();
        let is_white = shares.iter().all(|share| (share - 1.0).abs() < 1e-6);
        let is_black = shares.iter().all(|share| share.abs() < 1e-6);
        assert!(is_white || is_black, "frame {number} is neither");
        is_white
    });
    starts.collect()
}

#[test]
fn scenes_begin_where_much_changes() {
    for (sample, layout) in [
        (SampleFormat::U8, PlaneLayout::Yuv420),
        (SampleFormat::U10, PlaneLayout::Grey),
        (SampleFormat::U12, PlaneLayout::Yuv422),
        (SampleFormat::U16, PlaneLayout::Grey),
        (SampleFormat::F32, PlaneLayout::Yuv444),
    ] {
        let found = starts(clip(sample, layout), 25.3);
        let expected = [false, false, true, true, true, false, true];
        assert_eq!(found, expected, "{sample:?}");
        // Whole numbers must not round the average of 25.5 up.
        let found = starts(clip(sample, layout), 25.7);
        let expected = [false, false, true, true, false, false, true];
        assert_eq!(found, expected, "{sample:?}");
    }
}

/// Whatever floats make of the numbers.
#[test]
fn a_change_of_the_threshold_begins_no_scene() {
    for (first, change) in [(16, 3), (16, 19), (40, 25), (77, 59), (200, 1)] {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 48);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let paint = move |at: Position| (first + at.frame * change) as f32;
        let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let threshold = change as f32;
        assert_eq!(
            starts(source.clone(), threshold),
            [false; 2],
            "{first}, {change}"
        );
        let below = threshold - 0.01;
        assert_eq!(starts(source, below), [false, true], "{first}, {change}");
    }
}

/// As the docs say: where the next frame begins a scene.
#[test]
fn formulas_can_look_ahead() {
    let source = clip(SampleFormat::U8, PlaneLayout::Yuv420);
    let last = (LEVELS.len() - 1) as f32;
    let mask = source
        .clone()
        .scene_starts(25.3)
        .expect("a valid threshold");
    let is_next = Formula::from(SampleRead::clip(1).later(1)).is_above(0.0);
    let is_end = is_next & Formula::frame().is_below(last);
    let ends = source.calculate([mask], &PlaneFormulas::all(is_end.choose(255.0, 0.0)));
    let ends = ends.expect("every plane fits");
    let whites = (0..LEVELS.len()).map(|number| {
        let frame = revontulet_testkit::render_frame(&ends, number).expect("it renders");
        [0, 1, 2].map(|plane| shares(&frame, plane)[0] == 1.0)
    });
    let expected = [false, true, true, true, false, true, false];
    assert_eq!(
        whites.collect::<Vec<_>>(),
        expected.map(|end| [end; 3]),
        "all planes"
    );
}

#[test]
fn a_single_frame_begins_no_scene() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 8);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 9.0);
    assert_eq!(starts(source, 0.0), [false], "there is none before");
}

#[test]
fn what_does_not_fit_is_refused() {
    let grey = || clip(SampleFormat::U8, PlaneLayout::Grey);
    for threshold in [-1.0, 256.0, f32::NAN] {
        let error = grey().scene_starts(threshold);
        let error = error.expect_err("it is out of range").to_string();
        assert!(error.contains("threshold"), "{error}");
    }
    let rgb = clip(SampleFormat::U8, PlaneLayout::Rgb).scene_starts(25.5);
    let error = rgb.expect_err("it has no brightness").to_string();
    assert!(error.contains("scene_starts"), "{error}");
}

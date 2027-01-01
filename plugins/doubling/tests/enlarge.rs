//! Enlarging in both directions, on the CPU and on the GPU.

mod common;

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Eedi2Settings;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::EnlargeSides;
use revontulet_doubling::Enlarger;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_doubling::Nnedi3Neurons;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::SangnomSettings;
use revontulet_testkit::Position;

fn settings(times: usize, method: Enlarger) -> EnlargeSettings {
    let mut settings = EnlargeSettings::default();
    settings.times = times;
    settings.doubler = method;
    settings
}

fn methods() -> [Enlarger; 3] {
    [
        Enlarger::Nnedi3(Nnedi3Settings::default()),
        Enlarger::Eedi2(Eedi2Settings::default()),
        Enlarger::Sangnom(SangnomSettings::default()),
    ]
}

fn stating(chroma_location: ChromaLocation) -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.colour.chroma_location = chroma_location;
    properties
}

fn rows(frame: &Frame, plane: usize) -> Vec<&[u16]> {
    frame.rows(plane).expect("the right type").collect()
}

/// From the edge to the first sample and from there to the next, in luma samples across and
/// down.
type Places = [(f32, f32); 2];

fn places(layout: PlaneLayout, location: ChromaLocation, plane: usize) -> Places {
    let luma = (0.5, 1.0);
    let across = match location {
        ChromaLocation::Center | ChromaLocation::Top | ChromaLocation::Bottom => (1.0, 2.0),
        // The usual one, also if none is stated.
        _ => (0.5, 2.0),
    };
    let down = match location {
        ChromaLocation::TopLeft | ChromaLocation::Top => (0.5, 2.0),
        ChromaLocation::BottomLeft | ChromaLocation::Bottom => (1.5, 2.0),
        _ => (1.0, 2.0),
    };
    match layout {
        PlaneLayout::Yuv420 if plane > 0 => [across, down],
        PlaneLayout::Yuv422 if plane > 0 => [across, luma],
        _ => [luma, luma],
    }
}

/// In a picture that gets brighter evenly, each sample says where it is.
#[test]
fn nothing_moves() {
    let [nnedi3, eedi2, sangnom] = methods();
    let cases = [
        (PlaneLayout::Yuv420, ChromaLocation::Left, 2, &nnedi3),
        (PlaneLayout::Yuv420, ChromaLocation::Center, 4, &eedi2),
        (PlaneLayout::Yuv420, ChromaLocation::TopLeft, 8, &sangnom),
        (PlaneLayout::Yuv420, ChromaLocation::Top, 2, &sangnom),
        (PlaneLayout::Yuv420, ChromaLocation::BottomLeft, 4, &nnedi3),
        (PlaneLayout::Yuv420, ChromaLocation::Bottom, 2, &eedi2),
        (PlaneLayout::Yuv422, ChromaLocation::TopLeft, 4, &sangnom),
        (PlaneLayout::Yuv422, ChromaLocation::Unspecified, 2, &eedi2),
        (PlaneLayout::Yuv422, ChromaLocation::Center, 2, &nnedi3),
        (PlaneLayout::Yuv444, ChromaLocation::TopLeft, 2, &sangnom),
        (PlaneLayout::Rgb, ChromaLocation::Left, 2, &sangnom),
    ];
    for (layout, location, times, method) in cases {
        let brightness = move |at: Position, times: usize| {
            let [across, down] = places(layout, location, at.plane);
            let x = (across.0 + across.1 * at.x as f32) / times as f32;
            let y = (down.0 + down.1 * at.y as f32) / times as f32;
            5000.0 + 500.0 * x + 300.0 * y
        };
        let shape = FrameShape::new(SampleFormat::U16, layout, 64, 48);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip =
            revontulet_testkit::painted_clip(info, stating(location), move |at| brightness(at, 1));
        let made = clip
            .enlarge(&settings(times, method.clone()))
            .expect("valid");
        assert_eq!(
            (made.info().width, made.info().height),
            (64 * times, 48 * times)
        );
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        for plane in 0..3 {
            let rows = rows(&frame, plane);
            // Beyond the edges the slope ends.
            let edge = 8 * times;
            for (y, row) in rows.iter().enumerate().take(rows.len() - edge).skip(edge) {
                for (x, &found) in row.iter().enumerate().take(row.len() - edge).skip(edge) {
                    let at = Position {
                        frame: 0,
                        plane,
                        x,
                        y,
                    };
                    let expected = brightness(at, times);
                    // A quarter of a new sample to any side is at least 9 off.
                    assert!(
                        (f32::from(found) - expected).abs() < 5.0,
                        "{layout:?}, {location:?}, {times} times, {at:?}: {found}, not {expected}"
                    );
                }
            }
        }
    }
}

/// The slope goes along the side that gets longer. Along the other one every second line is
/// darker, which the least mixing would show.
#[test]
fn one_side_can_be_enlarged_alone() {
    for (sides, size) in [
        (EnlargeSides::Width, (128, 48)),
        (EnlargeSides::Height, (64, 96)),
    ] {
        let sample_at = move |at: Position, times: f32| {
            let (along, other) = match sides {
                EnlargeSides::Width => (at.x, at.y),
                _ => (at.y, at.x),
            };
            let place = (along as f32 + 0.5) / times;
            let dark = if other % 2 == 0 { 2000.0 } else { 0.0 };
            dark + 5000.0 + 200.0 * place
        };
        let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Yuv444, 64, 48);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            sample_at(at, 1.0)
        });
        let mut settings = settings(2, methods()[0].clone());
        settings.sides = sides;
        let made = clip.enlarge(&settings).expect("valid");
        assert_eq!((made.info().width, made.info().height), size, "{sides:?}");
        let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
        for (plane, y, x) in [(0, 20, 21), (0, 21, 20), (1, 25, 25), (2, 30, 40)] {
            let at = Position {
                frame: 0,
                plane,
                x,
                y,
            };
            let (found, expected) = (f32::from(rows(&frame, plane)[y][x]), sample_at(at, 2.0));
            // Half a new sample to a side is 50 off.
            assert!(
                (found - expected).abs() < 20.0,
                "{sides:?}, {at:?}: {found}, {expected}"
            );
        }
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn frames_keep_what_they_state() {
    let mut stated = stating(ChromaLocation::Top);
    stated.timestamp = Some(Rational::new(7, 25));
    stated.duration = Some(Rational::new(1, 25));
    let clip = common::clip(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        (16, 16),
        stated.clone(),
    );
    let made = clip.enlarge(&EnlargeSettings::default()).expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    stated.field_order = FieldOrder::Progressive;
    assert_eq!(frame.properties(), &stated);
    revontulet_testkit::check_gpu(&made, 1.0);
}

/// The last step makes hard edges a little brighter and darker than they were.
#[test]
fn hard_edges_stay_in_the_range() {
    let shape = FrameShape::new(SampleFormat::U10, PlaneLayout::Grey, 32, 24);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let paint = |at: Position| if at.x / 5 % 2 == 0 { 1023.0 } else { 0.0 };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = clip
        .enlarge(&settings(2, methods()[2].clone()))
        .expect("valid");
    let frame = revontulet_testkit::render_frame(&made, 0).expect("it renders");
    let most = rows(&frame, 0).into_iter().flatten().max();
    assert_eq!(most, Some(&1023));
    revontulet_testkit::check_gpu(&made, 1.0);
}

#[test]
fn settings_of_the_methods_count() {
    let [mut nnedi3, mut eedi2, mut sangnom] = methods();
    if let Enlarger::Nnedi3(settings) = &mut nnedi3 {
        settings.neurons = Nnedi3Neurons::N128;
    }
    if let Enlarger::Eedi2(settings) = &mut eedi2 {
        settings.steepness = 510;
        settings.line_contrast = 1020;
    }
    if let Enlarger::Sangnom(settings) = &mut sangnom {
        settings.threshold = [0.0; 3];
    }
    for (changed, usual) in [nnedi3, eedi2, sangnom].into_iter().zip(methods()) {
        let made = |method| {
            let properties = FrameProperties::default();
            let clip = common::clip(SampleFormat::U16, PlaneLayout::Grey, (48, 32), properties);
            let made = clip.enlarge(&settings(2, method)).expect("valid");
            revontulet_testkit::render_frame(&made, 0).expect("it renders")
        };
        let (changed, usual) = (made(changed), made(usual));
        assert_ne!(rows(&changed, 0), rows(&usual, 0));
    }
}

fn doubled(clip: Clip, method: &Enlarger, rows: FilledRows) -> Result<Clip> {
    match method {
        Enlarger::Nnedi3(settings) => {
            let mut settings = settings.clone();
            settings.rows = rows;
            clip.nnedi3(&settings)
        }
        Enlarger::Eedi2(settings) => {
            let mut settings = settings.clone();
            settings.rows = rows;
            clip.eedi2(&settings)
        }
        Enlarger::Sangnom(settings) => {
            let mut settings = settings.clone();
            settings.rows = rows;
            clip.sangnom(&settings)
        }
        _ => panic!("a method without a test"),
    }
}

/// In 4:2:0 too, where `eedi2` looks half as far for the colours.
#[test]
fn width_doubles_as_height_does() {
    let step = common::step(SampleFormat::U16);
    let clip = |layout, width, height, is_turned: bool| {
        let shape = FrameShape::new(SampleFormat::U16, layout, width, height);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            let (x, y) = if is_turned {
                (at.y, at.x)
            } else {
                (at.x, at.y)
            };
            // The edge is flat enough for `eedi2` to look far.
            let is_right = (y * 12 + x) % 160 < 80;
            step * (if is_right { 180.0 } else { 60.0 } + (x * 7 + y * 5) as f32 % 6.0)
        })
    };
    for layout in [PlaneLayout::Grey, PlaneLayout::Yuv420] {
        for (method, field) in
            methods()
                .iter()
                .zip([KeptField::Top, KeptField::Bottom, KeptField::Top])
        {
            let high = clip(layout, 96, 40, false);
            let high = doubled(high, method, FilledRows::Doubled(field)).expect("valid");
            let wide = clip(layout, 40, 96, true);
            let wide = doubled(wide, method, FilledRows::DoubledWidth(field)).expect("valid");
            let high = revontulet_testkit::render_frame(&high, 0).expect("it renders");
            let frame = revontulet_testkit::render_frame(&wide, 0).expect("it renders");
            for plane in 0..layout.plane_count() {
                let (high, wide) = (rows(&high, plane), rows(&frame, plane));
                assert_eq!((wide[0].len(), wide.len()), (high.len(), high[0].len()));
                for (y, row) in wide.iter().enumerate() {
                    for (x, &found) in row.iter().enumerate() {
                        assert_eq!(found, high[x][y], "{method:?}, {plane}, at {x}, {y}");
                    }
                }
            }
            revontulet_testkit::check_gpu(&wide, 1.0);
        }
    }
}

/// The colours of 4:2:2 have all their rows. So `eedi2` looks as far up and down there as in a
/// grey picture.
#[test]
fn colours_in_422_are_searched_as_far() {
    let made = |layout, width| {
        let shape = FrameShape::new(SampleFormat::U16, layout, width, 64);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let step = common::step(SampleFormat::U16);
        let paint = move |at: Position| {
            let is_right = at.x * 12 > at.y + 100;
            step * if is_right { 180.0 } else { 60.0 }
        };
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let mut settings = Eedi2Settings::default();
        settings.rows = FilledRows::DoubledWidth(KeptField::Top);
        let made = clip.eedi2(&settings).expect("valid");
        revontulet_testkit::render_frame(&made, 0).expect("it renders")
    };
    let (colours, grey) = (made(PlaneLayout::Yuv422, 64), made(PlaneLayout::Grey, 32));
    assert_eq!(rows(&colours, 1), rows(&grey, 0));
}

#[test]
fn the_gpu_enlarges_as_the_cpu_does() {
    for (sample, layout, times) in [
        (SampleFormat::U8, PlaneLayout::Yuv420, 2),
        (SampleFormat::U10, PlaneLayout::Yuv422, 4),
        (SampleFormat::U16, PlaneLayout::Rgb, 2),
        (SampleFormat::U12, PlaneLayout::Grey, 8),
    ] {
        for method in methods() {
            let properties = stating(ChromaLocation::TopLeft);
            let clip = common::clip(sample, layout, (48, 32), properties);
            let made = clip.enlarge(&settings(times, method)).expect("valid");
            revontulet_testkit::check_gpu(&made, 1.0);
        }
    }
    let clip = common::clip(
        SampleFormat::F32,
        PlaneLayout::Grey,
        (48, 32),
        FrameProperties::default(),
    );
    let made = clip.enlarge(&EnlargeSettings::default()).expect("valid");
    revontulet_testkit::check_gpu(&made, 1e-4);
}

#[test]
fn what_cannot_be_enlarged_is_refused() {
    let clip = |layout, size, properties| common::clip(SampleFormat::U8, layout, size, properties);
    for times in [0, 1, 3, 16] {
        let grey = clip(PlaneLayout::Grey, (16, 16), FrameProperties::default());
        let error = grey.enlarge(&settings(times, methods()[0].clone()));
        let error = error.expect_err("times").to_string();
        assert!(error.contains("2, 4 or 8"), "{error}");
    }
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::TopFirst;
    for (layout, properties, reason) in [
        (
            PlaneLayout::Yuv420,
            FrameProperties::default(),
            "chroma location",
        ),
        (PlaneLayout::Grey, interlaced, "interlaced"),
    ] {
        let made = clip(layout, (16, 16), properties).enlarge(&EnlargeSettings::default());
        let error = revontulet_testkit::render_frame(&made.expect("valid"), 0);
        let error = error.expect_err("it is refused").to_string();
        assert!(error.contains(reason), "{error}");
    }
    for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv422] {
        let made = clip(layout, (15, 16), FrameProperties::default());
        let error = made.enlarge(&EnlargeSettings::default());
        let error = error.expect_err("an odd width").to_string();
        assert!(error.contains("width is 15"), "{error}");
    }
}

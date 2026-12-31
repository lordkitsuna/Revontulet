//! `plane_minimum`, `plane_maximum` and `plane_average`.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_testkit::Position;

/// Where the smallest and the largest sample are.
#[derive(Clone, Copy, Debug)]
struct Places {
    smallest: [usize; 2],
    largest: [usize; 2],
}

/// Every plane differs, and so do the frames.
fn paint(places: Places, at: Position) -> f32 {
    let place = [at.x, at.y];
    let own = (at.plane * 3 + at.frame) as f32;
    if place == places.smallest {
        10.0 + own
    } else if place == places.largest {
        200.0 + own
    } else {
        (50 + (at.x * 7 + at.y * 13) % 100) as f32
    }
}

fn properties() -> FrameProperties {
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    properties.colour.chroma_location = ChromaLocation::Left;
    properties
}

fn clip(shape: FrameShape, places: Places) -> Clip {
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties(), move |at| paint(places, at))
}

/// The number that fills a plane of frame 1.
fn number<T: Sample + Into<f32>>(clip: &Clip, plane: usize) -> f32 {
    let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
    assert_eq!(frame.properties(), &properties(), "nothing else changes");
    let rows = frame.rows::<T>(plane).expect("the plane has this type");
    let samples: Vec<f32> = rows.flatten().map(|&sample| sample.into()).collect();
    let is_filled = samples.iter().all(|&sample| sample == samples[0]);
    assert!(is_filled, "plane {plane} has more than one number");
    samples[0]
}

fn check<T: Sample + Into<f32>>(shape: FrameShape, places: Places) {
    let source = clip(shape, places);
    let smallest = source.clone().plane_minimum();
    let largest = source.clone().plane_maximum();
    let average = source.clone().plane_average();
    for made in [&smallest, &largest] {
        assert_eq!(made.info().shape(), shape, "the shape stays");
        revontulet_testkit::check_gpu(made, 0.0);
    }
    revontulet_testkit::check_gpu(&average, 1e-3);
    for plane in 0..shape.layout.plane_count() {
        let own = (plane * 3) as f32;
        let context = format!("{shape:?}, {places:?}, plane {plane}");
        assert_eq!(number::<T>(&smallest, plane), 11.0 + own, "{context}");
        assert_eq!(number::<T>(&largest, plane), 201.0 + own, "{context}");
        let size = source.info().plane_size(plane).expect("the plane exists");
        let mut sum = 0.0;
        for y in 0..size.height {
            for x in 0..size.width {
                let at = Position {
                    frame: 1,
                    plane,
                    x,
                    y,
                };
                sum += f64::from(paint(places, at));
            }
        }
        let expected = (sum / (size.width * size.height) as f64) as f32;
        let expected = if shape.sample == SampleFormat::F32 {
            expected
        } else {
            expected.round()
        };
        let found = number::<T>(&average, plane);
        assert!(
            (found - expected).abs() < 1e-3,
            "{context}: {found}, {expected}"
        );
    }
}

#[test]
fn every_format_has_its_numbers_found() {
    let places = Places {
        smallest: [3, 4],
        largest: [16, 9],
    };
    let shape = |sample, layout| FrameShape::new(sample, layout, 70, 66);
    check::<u8>(shape(SampleFormat::U8, PlaneLayout::Yuv420), places);
    check::<u8>(shape(SampleFormat::U8, PlaneLayout::Yuv422), places);
    check::<u16>(shape(SampleFormat::U10, PlaneLayout::Rgb), places);
    check::<u16>(shape(SampleFormat::U16, PlaneLayout::Grey), places);
    check::<f32>(shape(SampleFormat::F32, PlaneLayout::Yuv444), places);
}

/// Where blocks begin and end, and where they are cut off, in one to four passes.
#[test]
fn no_place_is_missed() {
    for [width, height] in [[2, 1], [8, 8], [9, 8], [64, 65], [1, 100], [521, 3]] {
        let last = [width - 1, height - 1];
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, width, height);
        for (smallest, largest) in [([0, 0], last), (last, [0, 0])] {
            check::<f32>(shape, Places { smallest, largest });
        }
    }
}

/// Floats can be below 0, where nothing may stand in for a sample. And a picture can be a single
/// sample.
#[test]
fn floats_below_zero_are_found() {
    for side in [1, 20] {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, side, side);
        let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
        let paint = |at: Position| -1.0 - (at.x + at.y) as f32;
        let source = revontulet_testkit::painted_clip(info, properties(), paint);
        let last = (side - 1) as f32;
        let found = [
            source.clone().plane_minimum(),
            source.clone().plane_average(),
            source.plane_maximum(),
        ]
        .map(|made| {
            revontulet_testkit::check_gpu(&made, 1e-5);
            number::<f32>(&made, 0)
        });
        assert_eq!(found, [-1.0 - 2.0 * last, -1.0 - last, -1.0], "side {side}");
    }
}

/// The sum of so many samples needs more digits than a float has.
#[test]
fn averages_of_large_pictures_are_exact() {
    let shape = |sample| FrameShape::new(sample, PlaneLayout::Grey, 1920, 1080);
    let info = |sample| ClipInfo::try_new(shape(sample), 2).expect("a valid clip");
    let deep = |at: Position| (60_000 + (at.x + at.y) % 5) as f32;
    let deep = revontulet_testkit::painted_clip(info(SampleFormat::U16), properties(), deep);
    let deep = deep.plane_average();
    revontulet_testkit::check_gpu(&deep, 0.0);
    assert_eq!(number::<u16>(&deep, 0), 60_002.0);
    let float = |at: Position| 0.7 + (at.x % 2) as f32 * 0.1;
    let float = revontulet_testkit::painted_clip(info(SampleFormat::F32), properties(), float);
    let float = float.plane_average();
    revontulet_testkit::check_gpu(&float, 4e-6);
    let found = number::<f32>(&float, 0);
    assert!((found - 0.75).abs() < 1e-6, "{found}");
}

/// Also for interlaced 4:2:0, whose planes differ in size.
#[test]
fn formulas_can_use_the_numbers() {
    let places = Places {
        smallest: [3, 4],
        largest: [16, 9],
    };
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 70, 66);
    let source = clip(shape, places);
    let numbers = [
        source.clone().plane_minimum(),
        source.clone().plane_maximum(),
    ];
    let formula = (Formula::clip(2) - Formula::clip(1)) / 2.0;
    let made = source.calculate(numbers, &PlaneFormulas::all(formula));
    let made = made.expect("every size fits");
    revontulet_testkit::check_gpu(&made, 0.0);
    for plane in 0..3 {
        assert_eq!(number::<u8>(&made, plane), 95.0, "plane {plane}");
    }
}

//! Undoing enlargements, seen from outside.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_descale::DescaleArea;
use revontulet_descale::DescaleEdges;
use revontulet_descale::DescaleExt;
use revontulet_descale::DescaleKernel;
use revontulet_descale::DescaleSettings;
use revontulet_testkit::Position;

fn painted(
    sample: SampleFormat,
    layout: PlaneLayout,
    size: (usize, usize),
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let shape = FrameShape::new(sample, layout, size.0, size.1);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

/// Shapes with noise, from 0 to 1.
fn pattern(x: usize, y: usize) -> f32 {
    let mut state = (x * 7919 + y * 104_729) as u32;
    for shift in [15, 13] {
        state = (state ^ (state >> shift)).wrapping_mul(0x2c1b_3c6d);
    }
    let shape = if (x / 5 + y / 4) % 2 == 0 { 0.7 } else { 0.2 };
    shape + (state >> 24) as f32 / 1024.0
}

const SMALL: (usize, usize) = (40, 30);
const LARGE: (usize, usize) = (64, 45);

/// The pattern in [`SMALL`], enlarged to [`LARGE`] with straight lines and the
/// last sample repeated beyond the edges.
fn enlarged(at: Position) -> f32 {
    let split = |place: usize, small: usize, large: usize| {
        let place = (place as f32 + 0.5) * small as f32 / large as f32 - 0.5;
        let first = place.max(0.0).floor();
        let second = (first as usize + 1).min(small - 1);
        (first as usize, second, (place - first).max(0.0))
    };
    let (left, right, across) = split(at.x, SMALL.0, LARGE.0);
    let (top, bottom, down) = split(at.y, SMALL.1, LARGE.1);
    let row = |y: usize| pattern(left, y) * (1.0 - across) + pattern(right, y) * across;
    row(top) * (1.0 - down) + row(bottom) * down
}

/// Another program's enlargement comes back as it was.
#[test]
fn it_finds_the_picture_that_was_enlarged() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, LARGE, enlarged);
    let mut settings = DescaleSettings::default();
    settings.beyond_edges = DescaleEdges::Repeated;
    let small = clip.descale(SMALL.0, SMALL.1, &settings).expect("valid");
    let frame = revontulet_testkit::render_frame(&small, 0).expect("the frame renders");
    for (y, row) in frame.rows::<f32>(0).expect("floats").enumerate() {
        for (x, sample) in row.iter().enumerate() {
            let expected = pattern(x, y);
            assert!((sample - expected).abs() < 1e-4, "{x}, {y}: {sample}");
        }
    }
}

const KERNELS: [DescaleKernel; 7] = [
    DescaleKernel::Bilinear,
    DescaleKernel::bicubic(1.0 / 3.0, 1.0 / 3.0),
    DescaleKernel::bicubic(0.0, 0.5),
    DescaleKernel::lanczos(3),
    DescaleKernel::Spline16,
    DescaleKernel::Spline36,
    DescaleKernel::Spline64,
];

#[test]
fn kernels_do_the_same_on_the_gpu() {
    for kernel in KERNELS {
        let mut settings = DescaleSettings::default();
        settings.kernel = kernel;
        let clip = painted(SampleFormat::F32, PlaneLayout::Grey, LARGE, |at| {
            pattern(at.x, at.y)
        });
        let small = clip.descale(50, 33, &settings).expect("valid");
        revontulet_testkit::check_gpu(&small, 1e-5);
    }
}

#[test]
fn formats_and_areas_do_the_same_on_the_gpu() {
    let mut settings = DescaleSettings::default();
    settings.kernel = DescaleKernel::bicubic(0.0, 0.5);
    settings.area = Some(DescaleArea::new(0.3, -0.25, 39.5, 30.5));
    for edges in [
        DescaleEdges::Mirrored,
        DescaleEdges::Repeated,
        DescaleEdges::Black,
    ] {
        settings.beyond_edges = edges;
        let yuv = match edges {
            DescaleEdges::Black => SampleFormat::F32,
            _ => SampleFormat::U10,
        };
        for (sample, layout) in [
            (SampleFormat::U8, PlaneLayout::Rgb),
            (yuv, PlaneLayout::Yuv444),
        ] {
            let most = sample.max_value().map_or(1.0, f32::from);
            let paint = move |at: Position| pattern(at.x + at.plane, at.y) * most;
            let clip = painted(sample, layout, LARGE, paint);
            let small = clip.descale(40, 30, &settings).expect("valid");
            let tolerance = if most > 1.0 { 1.0 } else { 1e-5 };
            revontulet_testkit::check_gpu(&small, tolerance);
        }
    }
}

#[test]
fn areas_count_from_the_top_left() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, (90, 60), |at| {
        let place = |place: usize, start: f32| ((place as f32 + 0.5) / 3.0 + start) as usize;
        // The nearest small sample of an area from (2, 1) on. Its middle column and
        // row show it as it was.
        pattern(place(at.x, 2.0), place(at.y, 1.0))
    });
    let mut settings = DescaleSettings::default();
    settings.kernel = DescaleKernel::bicubic(0.0, 0.0);
    settings.area = Some(DescaleArea::new(2.0, 1.0, 30.0, 20.0));
    let small = clip.descale(32, 21, &settings).expect("valid");
    let frame = revontulet_testkit::render_frame(&small, 0).expect("the frame renders");
    let rows: Vec<&[f32]> = frame.rows(0).expect("floats").collect();
    // Shapes are far apart, so the right place comes closest.
    let error = |right: usize, down: usize| -> f32 {
        let mut sum = 0.0;
        for (y, row) in rows.iter().enumerate().take(16).skip(4) {
            for (x, sample) in row.iter().enumerate().take(26).skip(4) {
                sum += (sample - pattern(x + right - 1, y + down - 1)).abs();
            }
        }
        sum
    };
    let right_place = error(1, 1);
    for (right, down) in [(0, 1), (2, 1), (1, 0), (1, 2)] {
        assert!(right_place < 0.5 * error(right, down), "{right} {down}");
    }
}

#[test]
fn the_picture_keeps_its_proportions() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, LARGE.0, LARGE.1);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.pixel_aspect = Some(Rational::new(1, 1));
    let clip = revontulet_testkit::painted_clip(info, properties, |at| pattern(at.x, at.y));
    let small = clip.descale(LARGE.0 / 2, LARGE.1, &DescaleSettings::default());
    let small = small.expect("valid");
    let frame = revontulet_testkit::render_frame(&small, 0).expect("the frame renders");
    let expected = Some(Rational::new(2, 1));
    assert_eq!(frame.properties().pixel_aspect, expected, "half as wide");
    revontulet_testkit::check_gpu(&small, 1e-5);
}

#[test]
fn a_direction_that_keeps_its_size_stays() {
    let mut settings = DescaleSettings::default();
    // This one blurs.
    settings.kernel = DescaleKernel::bicubic(1.0 / 3.0, 1.0 / 3.0);
    let paint = |at: Position| pattern(at.x, 0);
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, LARGE, paint);
    for (width, height) in [LARGE, (LARGE.0, 30), (1, LARGE.1)] {
        let small = clip
            .clone()
            .descale(width, height, &settings)
            .expect("valid");
        if (width, height) != LARGE {
            revontulet_testkit::check_gpu(&small, 1e-5);
        }
        let frame = revontulet_testkit::render_frame(&small, 0).expect("the frame renders");
        assert_eq!(frame.rows::<f32>(0).expect("floats").count(), height);
        for row in frame.rows::<f32>(0).expect("floats") {
            assert_eq!(row.len(), width);
            for (x, sample) in row.iter().enumerate().filter(|_| width > 1) {
                assert!((sample - pattern(x, 0)).abs() < 1e-4, "{x}: {sample}");
            }
        }
    }
}

#[test]
fn what_makes_no_sense_is_refused() {
    let clip = |layout| painted(SampleFormat::U8, layout, LARGE, |_| 1.0);
    let refused = |layout, (width, height), settings: &DescaleSettings, wrong: &str| {
        let small = clip(layout).descale(width, height, settings);
        let error = small.map(|_| ()).expect_err(wrong);
        let is_right =
            matches!(&error, Error::InvalidArgument { argument, .. } if argument == wrong);
        assert!(is_right, "{error} should be about {wrong}");
    };
    let usual = DescaleSettings::default();
    for (width, height, wrong) in [
        (0, 30, "width"),
        (40, 0, "height"),
        (65, 30, "width"),
        (40, 46, "height"),
    ] {
        refused(PlaneLayout::Grey, (width, height), &usual, wrong);
    }
    refused(PlaneLayout::Yuv420, SMALL, &usual, "clip");
    for kernel in [
        DescaleKernel::lanczos(0),
        DescaleKernel::lanczos(17),
        DescaleKernel::bicubic(f64::NAN, 0.0),
        DescaleKernel::bicubic(0.0, 11.0),
    ] {
        let mut settings = usual.clone();
        settings.kernel = kernel;
        refused(PlaneLayout::Grey, SMALL, &settings, "kernel");
    }
    let mut black = usual.clone();
    black.beyond_edges = DescaleEdges::Black;
    refused(PlaneLayout::Grey, SMALL, &black, "beyond_edges");
    refused(PlaneLayout::Yuv444, SMALL, &black, "beyond_edges");
    for area in [
        DescaleArea::new(0.0, 0.0, 1.0, 30.0),
        DescaleArea::new(0.0, 0.0, 40.0, f64::INFINITY),
        DescaleArea::new(f64::NAN, 0.0, 40.0, 30.0),
        DescaleArea::new(0.0, 16.0, 40.0, 30.0),
        // It would have been shrunk.
        DescaleArea::new(0.0, 0.0, 65.0, 30.0),
    ] {
        let mut settings = usual.clone();
        settings.area = Some(area);
        refused(PlaneLayout::Grey, SMALL, &settings, "area");
    }
    // Every large sample is the average of two small ones.
    let mut halves = usual;
    let large = painted(SampleFormat::F32, PlaneLayout::Grey, (640, 45), |_| 1.0);
    halves.area = Some(DescaleArea::new(0.5, 0.0, 640.0, 45.0));
    let error = large
        .descale(640, 45, &halves)
        .map(|_| ())
        .expect_err("too much is lost");
    assert!(error.to_string().contains("too much was lost"), "{error}");
}

#[test]
fn interlaced_frames_are_refused() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 64, 45);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 1.0);
    let small = clip.descale(40, 30, &DescaleSettings::default());
    let error = revontulet_testkit::render_frame(&small.expect("valid"), 0);
    let error = error.expect_err("the frame must fail").to_string();
    assert!(error.contains("interlaced"), "{error}");
}

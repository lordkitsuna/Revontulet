//! Changing the sample format, plane layout and colours.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourDescription;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_filters::Conversion;
use revontulet_filters::Dither;
use revontulet_filters::FiltersExt;
use revontulet_filters::ResizeKernel;
use revontulet_testkit::Position;

/// HD video as files usually describe it.
fn hd() -> ColourDescription {
    let mut colour = ColourDescription::default();
    colour.primaries = ColourPrimaries::Bt709;
    colour.transfer = TransferFunction::Bt709;
    colour.matrix = MatrixCoefficients::Bt709;
    colour.range = ColourRange::Limited;
    colour.chroma_location = ChromaLocation::Left;
    colour
}

fn clip(
    sample: SampleFormat,
    layout: PlaneLayout,
    colour: ColourDescription,
    paint: impl Fn(Position) -> f32 + Send + Sync + 'static,
) -> Clip {
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, 32, 16), 1);
    let mut properties = FrameProperties::default();
    properties.colour = colour;
    revontulet_testkit::painted_clip(info.expect("a valid clip"), properties, paint)
}

fn flat(
    sample: SampleFormat,
    layout: PlaneLayout,
    colour: ColourDescription,
    values: [f32; 3],
) -> Clip {
    clip(sample, layout, colour, move |at| values[at.plane])
}

/// How far the GPU may be off: one step, or as much in floats.
fn gpu_tolerance(sample: SampleFormat) -> f32 {
    match sample {
        SampleFormat::F32 => 1.0 / 16_384.0,
        // Curves have less precision than 16 bits.
        SampleFormat::U16 => 4.0,
        _ => 1.0,
    }
}

/// Converts the first frame, and checks that the GPU does the same.
fn convert(clip: &Clip, conversion: &Conversion) -> Frame {
    let converted = clip.clone().convert(conversion).expect("it is supported");
    revontulet_testkit::check_gpu(&converted, gpu_tolerance(converted.info().sample));
    revontulet_testkit::render_frame(&converted, 0).expect("the frame renders")
}

/// Why the conversion fails, when it is set up or when it renders.
fn failure(clip: &Clip, conversion: &Conversion) -> String {
    let result = clip
        .clone()
        .convert(conversion)
        .and_then(|converted| revontulet_testkit::render_frame(&converted, 0));
    result.expect_err("the conversion must fail").to_string()
}

fn samples(frame: &Frame, plane: usize) -> Vec<f32> {
    fn read<T: revontulet_api::Sample + Into<f32>>(frame: &Frame, plane: usize) -> Vec<f32> {
        let rows = frame.rows::<T>(plane).expect("the plane has this type");
        rows.flatten().map(|sample| (*sample).into()).collect()
    }
    match frame.shape().sample {
        SampleFormat::U8 => read::<u8>(frame, plane),
        SampleFormat::F32 => read::<f32>(frame, plane),
        _ => read::<u16>(frame, plane),
    }
}

/// The one value of each plane, of a frame that is all one colour.
fn colour_of(frame: &Frame, tolerance: f32) -> Vec<f32> {
    let mut colour = Vec::new();
    for plane in 0..frame.shape().layout.plane_count() {
        let samples = samples(frame, plane);
        for sample in &samples {
            assert!(
                (sample - samples[0]).abs() <= tolerance,
                "plane {plane} is not flat: {sample} and {}",
                samples[0]
            );
        }
        colour.push(samples[0]);
    }
    colour
}

fn to_sample(sample: SampleFormat) -> Conversion {
    let mut conversion = Conversion::default();
    conversion.sample = Some(sample);
    conversion
}

fn undithered(mut conversion: Conversion) -> Conversion {
    conversion.dither = Dither::None;
    conversion
}

#[test]
fn more_bits_keep_every_value() {
    let ramp = |at: Position| ((at.x + at.y * 32) % 256) as f32;
    for (range, factor) in [
        (ColourRange::Limited, 4.0),
        (ColourRange::Full, 1023.0 / 255.0),
    ] {
        let mut colour = hd();
        colour.range = range;
        let clip = clip(SampleFormat::U8, PlaneLayout::Yuv420, colour, ramp);
        let ten = convert(&clip, &undithered(to_sample(SampleFormat::U10)));
        assert_eq!(
            ten.properties().colour,
            colour,
            "no colour property changes"
        );
        for (n, found) in samples(&ten, 0).into_iter().enumerate() {
            let expected = ((n % 256) as f32 * factor).round();
            assert_eq!(found, expected, "{range:?}, value {}", n % 256);
        }
    }
}

#[test]
fn there_and_back_changes_nothing() {
    for range in [ColourRange::Limited, ColourRange::Full] {
        let mut colour = hd();
        colour.range = range;
        for (sample, larger) in [
            (SampleFormat::U8, SampleFormat::U10),
            (SampleFormat::U8, SampleFormat::U16),
            (SampleFormat::U8, SampleFormat::F32),
            (SampleFormat::U12, SampleFormat::U16),
            (SampleFormat::U12, SampleFormat::F32),
            (SampleFormat::U16, SampleFormat::F32),
        ] {
            let max = f32::from(sample.max_value().expect("integers"));
            let paint = move |at: Position| ((at.x + at.y * 32) as f32 * max / 511.0).floor();
            let original = clip(sample, PlaneLayout::Yuv420, colour, paint);
            let there = original.clone().convert(&to_sample(larger));
            let mut back = to_sample(sample);
            back.colour.range = range;
            if range == ColourRange::Full && larger != SampleFormat::F32 {
                // The steps do not line up, so dithering would show.
                back = undithered(back);
            }
            let there = there.expect("it is supported");
            let there_range = revontulet_testkit::render_frame(&there, 0)
                .expect("the frame renders")
                .properties()
                .colour
                .range;
            match larger {
                SampleFormat::F32 => assert_eq!(there_range, ColourRange::Full),
                _ => assert_eq!(there_range, range),
            }
            let difference = revontulet_testkit::first_difference(
                &convert(&there, &back),
                &revontulet_testkit::render_frame(&original, 0).expect("the frame renders"),
            );
            assert_eq!(difference, None, "{sample:?} over {larger:?}, {range:?}");
        }
    }
}

/// The 8-bit values that ITU-R BT.709 and BT.601 give for pure colours.
#[test]
fn rgb_becomes_the_published_yuv() {
    for (matrix, rgb, yuv) in [
        (
            MatrixCoefficients::Bt709,
            [255.0, 0.0, 0.0],
            [63.0, 102.0, 240.0],
        ),
        (
            MatrixCoefficients::Bt709,
            [0.0, 255.0, 0.0],
            [173.0, 42.0, 26.0],
        ),
        (
            MatrixCoefficients::Bt709,
            [0.0, 0.0, 255.0],
            [32.0, 240.0, 118.0],
        ),
        (MatrixCoefficients::Bt709, [255.0; 3], [235.0, 128.0, 128.0]),
        (
            MatrixCoefficients::Smpte170M,
            [255.0, 0.0, 0.0],
            [81.0, 90.0, 240.0],
        ),
        (
            MatrixCoefficients::Smpte170M,
            [0.0, 0.0, 255.0],
            [41.0, 240.0, 110.0],
        ),
    ] {
        let mut colour = hd();
        colour.range = ColourRange::Full;
        let clip = flat(SampleFormat::U8, PlaneLayout::Rgb, colour, rgb);
        let mut conversion = undithered(Conversion::default());
        conversion.layout = Some(PlaneLayout::Yuv420);
        conversion.colour.matrix = matrix;
        conversion.colour.range = ColourRange::Limited;
        conversion.colour.chroma_location = ChromaLocation::TopLeft;
        let frame = convert(&clip, &conversion);
        assert_eq!(colour_of(&frame, 0.0), yuv, "{matrix:?} {rgb:?}");
        let mut expected = colour;
        expected.matrix = matrix;
        expected.range = ColourRange::Limited;
        expected.chroma_location = ChromaLocation::TopLeft;
        assert_eq!(frame.properties().colour, expected);
    }
}

#[test]
fn yuv_becomes_rgb() {
    let clip = flat(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        hd(),
        [63.0, 102.0, 240.0],
    );
    let mut conversion = undithered(to_sample(SampleFormat::F32));
    conversion.layout = Some(PlaneLayout::Rgb);
    let frame = convert(&clip, &conversion);
    for (found, expected) in colour_of(&frame, 1e-5).iter().zip([1.0, 0.0, 0.0]) {
        assert!(
            (found - expected).abs() < 0.005,
            "{found} is not {expected}"
        );
    }
    let mut expected = hd();
    expected.matrix = MatrixCoefficients::Identity;
    expected.range = ColourRange::Full;
    expected.chroma_location = ChromaLocation::Unspecified;
    assert_eq!(frame.properties().colour, expected);
}

#[test]
fn another_matrix_keeps_the_colour() {
    // Pure red, from BT.709 to BT.601.
    let clip = flat(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        hd(),
        [63.0, 102.0, 240.0],
    );
    let mut conversion = undithered(Conversion::default());
    conversion.colour.matrix = MatrixCoefficients::Smpte170M;
    let frame = convert(&clip, &conversion);
    for (found, expected) in colour_of(&frame, 0.0).iter().zip([81.0, 90.0, 240.0]) {
        assert!((found - expected).abs() <= 1.0, "{found} is not {expected}");
    }
    let mut expected = hd();
    expected.matrix = MatrixCoefficients::Smpte170M;
    assert_eq!(frame.properties().colour, expected);
}

#[test]
fn another_transfer_and_primaries_go_through_light() {
    let mut colour = hd();
    colour.transfer = TransferFunction::Linear;
    let clip = flat(
        SampleFormat::F32,
        PlaneLayout::Rgb,
        colour,
        [0.18, 0.18, 0.18],
    );
    let mut conversion = Conversion::default();
    conversion.colour.transfer = TransferFunction::Srgb;
    conversion.colour.primaries = ColourPrimaries::Bt2020;
    let frame = convert(&clip, &conversion);
    for found in colour_of(&frame, 0.0) {
        assert!((found - 0.4614).abs() < 1e-3, "grey stays grey: {found}");
    }
    assert_eq!(frame.properties().colour.transfer, TransferFunction::Srgb);
    assert_eq!(frame.properties().colour.primaries, ColourPrimaries::Bt2020);

    // Red of BT.709 in BT.2020, as ITU-R BT.2087 gives it.
    let clip = flat(SampleFormat::F32, PlaneLayout::Rgb, colour, [1.0, 0.0, 0.0]);
    conversion.colour.transfer = TransferFunction::Unspecified;
    let frame = convert(&clip, &conversion);
    for (found, expected) in colour_of(&frame, 0.0).iter().zip([0.6274, 0.0691, 0.0164]) {
        assert!((found - expected).abs() < 1e-4, "{found} is not {expected}");
    }
}

#[test]
fn curves_with_two_names_change_only_the_property() {
    let clip = flat(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        hd(),
        [90.0, 70.0, 200.0],
    );
    let mut conversion = Conversion::default();
    conversion.colour.transfer = TransferFunction::Smpte170M;
    let frame = convert(&clip, &conversion);
    assert_eq!(colour_of(&frame, 0.0), [90.0, 70.0, 200.0]);
    assert_eq!(
        frame.properties().colour.transfer,
        TransferFunction::Smpte170M
    );
}

#[test]
fn grey_gains_and_loses_chroma() {
    let grey = flat(SampleFormat::U8, PlaneLayout::Grey, hd(), [90.0, 0.0, 0.0]);
    let mut conversion = Conversion::default();
    conversion.layout = Some(PlaneLayout::Yuv422);
    let coloured = convert(&grey, &conversion);
    assert_eq!(colour_of(&coloured, 0.0), [90.0, 128.0, 128.0]);

    let mut to_rgb = to_sample(SampleFormat::F32);
    to_rgb.layout = Some(PlaneLayout::Rgb);
    let expected = (90.0 - 16.0) / 219.0;
    for found in colour_of(&convert(&grey, &to_rgb), 0.0) {
        assert!((found - expected).abs() < 1e-6, "{found} is not {expected}");
    }

    let yuv = flat(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        hd(),
        [90.0, 70.0, 200.0],
    );
    conversion.layout = Some(PlaneLayout::Grey);
    let frame = convert(&yuv, &conversion);
    assert_eq!(colour_of(&frame, 0.0), [90.0]);
    let location = frame.properties().colour.chroma_location;
    assert_eq!(location, ChromaLocation::Unspecified);
}

/// The same ramp in luma and chroma stays the same picture when chroma changes
/// its resolution or place.
#[test]
fn chroma_moves_to_its_new_place() {
    let paint = |at: Position| match at.plane {
        0 => (at.x as f32 + 0.5) / 100.0,
        _ => (2.0 * at.x as f32 + 0.5) / 100.0,
    };
    let source = clip(SampleFormat::F32, PlaneLayout::Yuv420, hd(), paint);
    for (layout, location, step, first) in [
        (PlaneLayout::Yuv444, ChromaLocation::Unspecified, 1.0, 0.5),
        (PlaneLayout::Yuv422, ChromaLocation::Unspecified, 2.0, 0.5),
        (PlaneLayout::Yuv422, ChromaLocation::Center, 2.0, 1.0),
        (PlaneLayout::Yuv420, ChromaLocation::Center, 2.0, 1.0),
    ] {
        let mut conversion = Conversion::default();
        conversion.layout = Some(layout);
        conversion.colour.chroma_location = location;
        let frame = convert(&source, &conversion);
        let row: Vec<f32> = frame
            .rows::<f32>(1)
            .expect("floats")
            .next()
            .expect("a first row")
            .to_vec();
        for (x, found) in row.iter().enumerate().skip(6).take(row.len() - 12) {
            let expected = (step * x as f32 + first) / 100.0;
            assert!(
                (found - expected).abs() < 1e-4,
                "{layout:?} {location:?}, column {x}: {found} is not {expected}"
            );
        }
        let stated = frame.properties().colour.chroma_location;
        match (layout, location) {
            (PlaneLayout::Yuv444, _) => assert_eq!(stated, ChromaLocation::Unspecified),
            (_, ChromaLocation::Unspecified) => assert_eq!(stated, ChromaLocation::Left),
            _ => assert_eq!(stated, location),
        }
    }
}

/// The filters keep what they worked out for the last frame.
#[test]
fn every_frame_is_converted_by_what_it_states() {
    let mut other = hd();
    other.matrix = MatrixCoefficients::Smpte170M;
    other.chroma_location = ChromaLocation::Center;
    let paint = |at: Position| (40 + at.x * 5 + at.y * 3 + at.plane * 20) as f32;
    let parts = [hd(), hd(), other, hd()]
        .map(|colour| clip(SampleFormat::U8, PlaneLayout::Yuv420, colour, paint));
    let mut to_rgb = Conversion::default();
    to_rgb.sample = Some(SampleFormat::F32);
    to_rgb.layout = Some(PlaneLayout::Rgb);
    let filters: [&dyn Fn(Clip) -> Clip; 2] = [
        &|clip| clip.convert(&to_rgb).expect("it is supported"),
        &|clip| {
            let resized = clip.resize(24, 12, ResizeKernel::Spline36);
            resized.expect("it is supported")
        },
    ];
    for (number, filter) in filters.iter().enumerate() {
        let [first, rest @ ..] = parts.clone();
        let joined = filter(first.splice(rest).expect("they are alike"));
        let tolerance = gpu_tolerance(joined.info().sample);
        revontulet_testkit::check_gpu(&joined, tolerance);
        let frames = revontulet_testkit::render_all(&joined).expect("they render");
        let alone = parts.clone().map(|part| {
            let frame = revontulet_testkit::render_frame(&filter(part), 0);
            frame.expect("it renders")
        });
        for (n, (found, expected)) in frames.iter().zip(&alone).enumerate() {
            let difference = revontulet_testkit::first_difference(found, expected);
            assert_eq!(difference, None, "filter {number}, frame {n}");
        }
        let is_same = revontulet_testkit::first_difference(&alone[1], &alone[2]).is_none();
        assert!(!is_same, "filter {number}: the two kinds have to differ");
    }
}

#[test]
fn dithering_keeps_the_average() {
    let mut colour = hd();
    colour.range = ColourRange::Full;
    // 100.25 in 8 bits.
    let clip = flat(
        SampleFormat::F32,
        PlaneLayout::Grey,
        colour,
        [100.25 / 255.0, 0.0, 0.0],
    );
    let mut conversion = to_sample(SampleFormat::U8);
    conversion.colour.range = ColourRange::Full;
    let dithered = samples(&convert(&clip, &conversion), 0);
    let average = dithered.iter().sum::<f32>() / dithered.len() as f32;
    assert!((average - 100.25).abs() < 0.01, "the average is {average}");
    let plain = convert(&clip, &undithered(conversion));
    assert_eq!(colour_of(&plain, 0.0), [100.0]);
}

#[test]
fn unknown_properties_are_errors_only_when_needed() {
    let unknown = ColourDescription::default();
    let yuv = |colour| flat(SampleFormat::U8, PlaneLayout::Yuv420, colour, [90.0; 3]);
    let ten_bits = to_sample(SampleFormat::U10);
    assert!(
        failure(&yuv(unknown), &ten_bits).contains("range"),
        "8 to 10 bits"
    );

    let mut to_rgb = Conversion::default();
    to_rgb.layout = Some(PlaneLayout::Rgb);
    for (what, forget) in [
        (
            "matrix",
            (|colour| colour.matrix = MatrixCoefficients::Unspecified)
                as fn(&mut ColourDescription),
        ),
        ("range", |colour| colour.range = ColourRange::Unspecified),
        ("chroma location", |colour| {
            colour.chroma_location = ChromaLocation::Unspecified
        }),
    ] {
        let mut colour = hd();
        forget(&mut colour);
        let message = failure(&yuv(colour), &to_rgb);
        assert!(message.contains(what), "{what}: {message}");
    }

    // Moving chroma needs neither the range nor the matrix.
    let mut colour = unknown;
    colour.chroma_location = ChromaLocation::Left;
    let mut full_chroma = Conversion::default();
    full_chroma.layout = Some(PlaneLayout::Yuv444);
    assert_eq!(
        colour_of(&convert(&yuv(colour), &full_chroma), 0.0),
        [90.0; 3]
    );
}

#[test]
fn impossible_conversions_fail_before_rendering() {
    let refused = |clip: &Clip, change: fn(&mut Conversion)| {
        let mut conversion = Conversion::default();
        change(&mut conversion);
        clip.clone().convert(&conversion).is_err()
    };
    let rgb = flat(SampleFormat::F32, PlaneLayout::Rgb, hd(), [0.5; 3]);
    let yuv = flat(SampleFormat::U8, PlaneLayout::Yuv420, hd(), [90.0; 3]);
    assert!(
        refused(&rgb, |to| to.layout = Some(PlaneLayout::Yuv444)),
        "no matrix"
    );
    assert!(
        refused(&rgb, |to| to.sample = Some(SampleFormat::U8)),
        "no range"
    );
    assert!(
        refused(&rgb, |to| {
            to.layout = Some(PlaneLayout::Yuv420);
            to.colour.matrix = MatrixCoefficients::Bt709;
        }),
        "no chroma location"
    );
    assert!(
        refused(&rgb, |to| to.colour.matrix = MatrixCoefficients::Bt709),
        "RGB"
    );
    assert!(
        refused(&rgb, |to| to.colour.range = ColourRange::Limited),
        "floats"
    );
    assert!(
        refused(&yuv, |to| to.colour.matrix = MatrixCoefficients::ICtCp),
        "ICtCp"
    );
    assert!(
        refused(&yuv, |to| to.colour.transfer = TransferFunction::Log100),
        "Log"
    );
}

#[test]
fn hdr_and_interlaced_video_are_not_mishandled() {
    let mut colour = hd();
    colour.transfer = TransferFunction::Pq;
    let pq = flat(
        SampleFormat::U10,
        PlaneLayout::Yuv420,
        colour,
        [400.0, 512.0, 512.0],
    );
    let mut to_sdr = Conversion::default();
    to_sdr.colour.transfer = TransferFunction::Bt709;
    assert!(
        failure(&pq, &to_sdr).contains("tone mapping"),
        "PQ to BT.709"
    );
    let mut to_bt2020 = undithered(Conversion::default());
    to_bt2020.colour.primaries = ColourPrimaries::Bt2020;
    assert_eq!(
        colour_of(&convert(&pq, &to_bt2020), 0.0),
        [400.0, 512.0, 512.0]
    );

    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 16, 16);
    let mut properties = FrameProperties::default();
    properties.colour = hd();
    properties.field_order = FieldOrder::TopFirst;
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let interlaced = revontulet_testkit::painted_clip(info, properties, |_| 90.0);
    let mut full_chroma = Conversion::default();
    full_chroma.layout = Some(PlaneLayout::Yuv444);
    assert!(
        failure(&interlaced, &full_chroma).contains("interlaced"),
        "two moments"
    );
    convert(&interlaced, &to_sample(SampleFormat::U10));
}

/// Files can state the matrix `Identity` for YUV, which then holds RGB.
#[test]
fn rgb_in_yuv_planes_is_refused() {
    let mut colour = hd();
    colour.range = ColourRange::Full;
    colour.matrix = MatrixCoefficients::Identity;
    let mut to_rgb = Conversion::default();
    to_rgb.layout = Some(PlaneLayout::Rgb);
    let mut to_limited = Conversion::default();
    to_limited.colour.range = ColourRange::Limited;
    for layout in [PlaneLayout::Yuv444, PlaneLayout::Yuv420] {
        let clip = flat(SampleFormat::U8, layout, colour, [200.0, 100.0, 50.0]);
        for conversion in [&to_rgb, &to_limited, &to_sample(SampleFormat::F32)] {
            let message = failure(&clip, conversion);
            assert!(message.contains("hold RGB"), "{layout:?}: {message}");
        }
        let same = convert(&clip, &Conversion::default());
        assert_eq!(colour_of(&same, 0.0), [200.0, 100.0, 50.0]);
    }
    let grey = flat(SampleFormat::U8, PlaneLayout::Grey, colour, [200.0; 3]);
    assert_eq!(colour_of(&convert(&grey, &to_rgb), 0.0), [200.0; 3]);
    let mut to_yuv = Conversion::default();
    to_yuv.layout = Some(PlaneLayout::Yuv444);
    let frame = convert(&grey, &to_yuv);
    assert_eq!(colour_of(&frame, 0.0), [200.0, 128.0, 128.0]);
    let matrix = frame.properties().colour.matrix;
    assert_eq!(matrix, MatrixCoefficients::Unspecified);
}

#[test]
fn hdr_colours_beyond_the_range_stay_numbers() {
    for transfer in [TransferFunction::Pq, TransferFunction::Hlg] {
        let mut colour = hd();
        colour.transfer = transfer;
        colour.primaries = ColourPrimaries::Bt2020;
        colour.matrix = MatrixCoefficients::Bt2020NonConstant;
        let mut conversion = to_sample(SampleFormat::F32);
        conversion.layout = Some(PlaneLayout::Rgb);
        conversion.colour.primaries = ColourPrimaries::DisplayP3;
        for values in [[940.0, 1023.0, 512.0], [1023.0, 960.0, 1023.0], [0.0; 3]] {
            let clip = flat(SampleFormat::U10, PlaneLayout::Yuv444, colour, values);
            for found in colour_of(&convert(&clip, &conversion), 0.0) {
                assert!(found.is_finite(), "{transfer:?} {values:?}: {found}");
            }
        }
        // Grey has no colour that other primaries could change.
        let grey = flat(
            SampleFormat::U10,
            PlaneLayout::Yuv444,
            colour,
            [502.0, 512.0, 512.0],
        );
        for found in colour_of(&convert(&grey, &conversion), 0.0) {
            assert!(
                (found - 0.5).abs() < 1e-3,
                "{transfer:?}: {found} is not 0.5"
            );
        }
    }
}

#[test]
fn floats_that_are_no_numbers_become_black() {
    let mut conversion = to_sample(SampleFormat::U8);
    conversion.colour.range = ColourRange::Full;
    for (value, expected) in [(f32::NAN, 0.0), (-9.0, 0.0), (f32::INFINITY, 255.0)] {
        let clip = flat(SampleFormat::F32, PlaneLayout::Grey, hd(), [value; 3]);
        assert_eq!(colour_of(&convert(&clip, &conversion), 0.0), [expected]);
    }
}

/// Each curve and its inverse, also for values below 0 and above 1.
#[test]
fn the_gpu_follows_every_curve() {
    for transfer in [
        TransferFunction::Bt709,
        TransferFunction::Srgb,
        TransferFunction::Smpte240M,
        TransferFunction::Gamma22,
        TransferFunction::Gamma28,
        TransferFunction::Pq,
        TransferFunction::Hlg,
    ] {
        let mut colour = hd();
        colour.transfer = transfer;
        colour.primaries = ColourPrimaries::Bt2020;
        colour.matrix = MatrixCoefficients::Identity;
        let ramp = |at: Position| match at.x {
            0 => f32::NAN,
            x => (at.y * 32 + x + at.plane * 5) as f32 / 256.0 - 0.5,
        };
        let clip = clip(SampleFormat::F32, PlaneLayout::Rgb, colour, ramp);
        let mut conversion = Conversion::default();
        conversion.colour.primaries = ColourPrimaries::Bt709;
        convert(&clip, &conversion);
    }
}

//! The filters that move or relabel frames, and scaling.

use revontulet_api::ChromaLocation;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourDescription;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::MatrixCoefficients;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::SampleFormat;
use revontulet_filters::FiltersExt;
use revontulet_filters::ResizeKernel;
use revontulet_testkit::Position;

fn info(sample: SampleFormat, layout: PlaneLayout, width: usize, height: usize) -> ClipInfo {
    let shape = FrameShape::new(sample, layout, width, height);
    let mut info = ClipInfo::try_new(shape, 10).expect("a valid clip");
    info.frame_rate = Some(Rational::new(25, 1));
    info
}

fn generated(sample: SampleFormat, layout: PlaneLayout) -> Clip {
    revontulet_testkit::generated_clip(info(sample, layout, 16, 12))
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

/// The same, after checking that the GPU does the same.
fn render_on_both(clip: &Clip, n: usize) -> Frame {
    let tolerance = match clip.info().sample {
        SampleFormat::F32 => 1.0 / 16_384.0,
        _ => 1.0,
    };
    revontulet_testkit::check_gpu(clip, tolerance);
    render(clip, n)
}

/// The reason why frame 0 fails.
fn failure(clip: &Clip) -> String {
    let error = revontulet_testkit::render_frame(clip, 0).expect_err("the frame must fail");
    error.to_string()
}

fn plane<T: revontulet_api::Sample>(frame: &Frame, plane: usize) -> Vec<Vec<T>> {
    let rows = frame.rows::<T>(plane).expect("the plane has this type");
    rows.map(<[T]>::to_vec).collect()
}

fn with_field_order(clip_info: ClipInfo, order: FieldOrder) -> Clip {
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    properties.colour.chroma_location = ChromaLocation::Left;
    let paint = |at: Position| (at.y * 16 + at.x) as f32;
    revontulet_testkit::painted_clip(clip_info, properties, paint)
}

#[test]
fn trim_keeps_the_frames_asked_for() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    let trimmed = clip.clone().trim(3..=5).expect("frames 3 to 5 exist");
    assert_eq!(trimmed.info().frame_count, 3);
    for n in 0..3 {
        let difference =
            revontulet_testkit::first_difference(&render(&trimmed, n), &render(&clip, n + 3));
        assert_eq!(difference, None, "frame {n}");
    }
    assert!(
        matches!(
            clip.trim(8..11).err(),
            Some(Error::InvalidArgument { filter, .. }) if filter == "trim"
        ),
        "there is no frame 10"
    );
}

#[test]
fn splice_joins_clips_and_counts_time_anew() {
    let clip = generated(SampleFormat::U10, PlaneLayout::Yuv422);
    let [first, second] =
        [7..10, 0..2].map(|frames| clip.clone().trim(frames).expect("the frames exist"));
    let joined = first.splice([second]).expect("the formats are equal");
    assert_eq!(joined.info().frame_count, 5);
    assert_eq!(joined.info().frame_rate, Some(Rational::new(25, 1)));
    for (n, original) in [7, 8, 9, 0, 1].into_iter().enumerate() {
        let (found, expected) = (render(&joined, n), render(&clip, original));
        let mut properties = expected.properties().clone();
        let time = Rational::new(i64::try_from(n).expect("a small number"), 25);
        properties.timestamp = time.reduced();
        let expected = expected.with_properties(properties);
        let difference = revontulet_testkit::first_difference(&found, &expected);
        assert_eq!(difference, None, "frame {n}");
    }
}

#[test]
fn splice_of_different_rates_has_no_times() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Grey);
    let mut slower = clip.info().clone();
    slower.frame_rate = Some(Rational::new(24, 1));
    let slower = revontulet_testkit::generated_clip(slower);
    let joined = clip
        .clone()
        .splice([slower])
        .expect("the formats are equal");
    assert_eq!(joined.info().frame_rate, None);
    assert_eq!(render(&joined, 12).properties().timestamp, None);

    let other = generated(SampleFormat::U10, PlaneLayout::Grey);
    assert!(
        clip.splice([other]).is_err(),
        "8 and 10 bits cannot be joined"
    );
}

#[test]
fn crop_cuts_every_plane_at_the_same_place() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    let cropped = clip.clone().crop(4..10, 2..).expect("the edges are even");
    assert_eq!((cropped.info().width, cropped.info().height), (6, 10));
    let (whole, part) = (render(&clip, 1), render_on_both(&cropped, 1));
    assert_eq!(whole.properties(), part.properties());
    for (number, left, top, width) in [(0, 4, 2, 6), (1, 2, 1, 3), (2, 2, 1, 3)] {
        let expected: Vec<Vec<u8>> = plane::<u8>(&whole, number)[top..]
            .iter()
            .map(|row| row[left..left + width].to_vec())
            .collect();
        assert_eq!(plane::<u8>(&part, number), expected, "plane {number}");
    }
}

#[test]
fn crop_does_not_cut_through_chroma() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    assert!(clip.clone().crop(1.., ..).is_err(), "an odd first column");
    assert!(clip.crop(.., ..5).is_err(), "an odd last row");
    let clip =
        revontulet_testkit::generated_clip(info(SampleFormat::U8, PlaneLayout::Yuv420, 15, 11));
    let cropped = clip.crop(2.., 4..).expect("odd edges may stay");
    assert_eq!((cropped.info().width, cropped.info().height), (13, 7));
    render_on_both(&cropped, 0);
}

#[test]
fn crop_keeps_track_of_fields() {
    let clip =
        |layout| with_field_order(info(SampleFormat::U8, layout, 16, 12), FieldOrder::TopFirst);
    let order = |layout, top: usize| {
        let cropped = clip(layout).crop(.., top..).expect("the rows exist");
        revontulet_testkit::render_frame(&cropped, 0)
            .ok()
            .map(|frame| frame.properties().field_order)
    };
    assert_eq!(order(PlaneLayout::Yuv422, 2), Some(FieldOrder::TopFirst));
    assert_eq!(order(PlaneLayout::Yuv422, 1), Some(FieldOrder::BottomFirst));
    assert_eq!(order(PlaneLayout::Yuv420, 4), Some(FieldOrder::TopFirst));
    assert_eq!(
        order(PlaneLayout::Yuv420, 2),
        None,
        "chroma would swap alone"
    );
}

#[test]
fn set_colour_changes_only_what_it_states() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    let mut colour = ColourDescription::default();
    colour.matrix = MatrixCoefficients::Bt709;
    colour.range = ColourRange::Full;
    let changed = clip.clone().set_colour(colour);
    let (before, after) = (render(&clip, 2), render(&changed, 2));
    let mut expected = before.properties().clone();
    expected.colour.matrix = MatrixCoefficients::Bt709;
    expected.colour.range = ColourRange::Full;
    assert_eq!(expected.colour.primaries, ColourPrimaries::Bt709);
    assert_eq!(after.properties(), &expected);
    assert_eq!(plane::<u8>(&before, 1), plane::<u8>(&after, 1));
}

#[test]
fn set_field_order_changes_only_that() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    let changed = clip.clone().set_field_order(FieldOrder::BottomFirst);
    let (before, after) = (render(&clip, 2), render(&changed, 2));
    let mut expected = before.properties().clone();
    assert_ne!(expected.field_order, FieldOrder::BottomFirst);
    expected.field_order = FieldOrder::BottomFirst;
    assert_eq!(after.properties(), &expected);
    assert_eq!(plane::<u8>(&before, 1), plane::<u8>(&after, 1));
}

#[test]
fn resize_keeps_flat_pictures_flat_in_every_format() {
    for (sample, value) in [
        (SampleFormat::U8, 255.0),
        (SampleFormat::U10, 1023.0),
        (SampleFormat::U16, 65_535.0),
        (SampleFormat::F32, -0.25),
    ] {
        for layout in [PlaneLayout::Yuv420, PlaneLayout::Yuv422, PlaneLayout::Rgb] {
            let mut properties = FrameProperties::default();
            properties.colour.chroma_location = ChromaLocation::Left;
            let info = info(sample, layout, 33, 21);
            let clip = revontulet_testkit::painted_clip(info, properties.clone(), move |_| value);
            let kernel = ResizeKernel::Lanczos { taps: 3 };
            for (width, height) in [(17, 50), (1, 1), (100, 21)] {
                let resized = clip.clone().resize(width, height, kernel);
                let frame = render_on_both(&resized.expect("the size is valid"), 0);
                assert_eq!(frame.properties(), &properties);
                assert_eq!((frame.shape().width, frame.shape().height), (width, height));
                for number in 0..3 {
                    let samples: Vec<f32> = match sample {
                        SampleFormat::U8 => floats::<u8>(&frame, number),
                        SampleFormat::F32 => floats::<f32>(&frame, number),
                        _ => floats::<u16>(&frame, number),
                    };
                    for found in samples {
                        assert!(
                            (found - value).abs() < 1e-5,
                            "{sample:?} {layout:?} {width}x{height}: {found}"
                        );
                    }
                }
            }
        }
    }
}

fn floats<T: revontulet_api::Sample + Into<f32>>(frame: &Frame, number: usize) -> Vec<f32> {
    let rows = plane::<T>(frame, number);
    rows.into_iter().flatten().map(Into::into).collect()
}

/// A ramp that is the same picture in luma and chroma has to stay so, whatever
/// the chroma location.
#[test]
fn resize_keeps_chroma_in_place() {
    for (location, across, down) in [
        (ChromaLocation::Left, 0.5, 1.0),
        (ChromaLocation::Center, 1.0, 1.0),
        (ChromaLocation::TopLeft, 0.5, 0.5),
        (ChromaLocation::Bottom, 1.0, 1.5),
    ] {
        let mut properties = FrameProperties::default();
        properties.colour.chroma_location = location;
        let picture = move |at: Position, scale: f32| {
            let (x, y) = (at.x as f32, at.y as f32);
            match at.plane {
                0 => ((x + 0.5) + 3.0 * (y + 0.5)) * scale,
                _ => ((2.0 * x + across) + 3.0 * (2.0 * y + down)) * scale,
            }
        };
        let layout = PlaneLayout::Yuv420;
        let info = info(SampleFormat::F32, layout, 64, 64);
        let clip = revontulet_testkit::painted_clip(info, properties, move |at| picture(at, 1.0));
        for size in [32_u8, 96] {
            let resized =
                clip.clone()
                    .resize(usize::from(size), usize::from(size), ResizeKernel::Spline36);
            let resized = resized.expect("the size is valid");
            // Relative to values in the hundreds.
            revontulet_testkit::check_gpu(&resized, 0.01);
            let frame = revontulet_testkit::render_frame(&resized, 0).expect("it renders");
            let scale = 64.0 / f32::from(size);
            for number in 0..3 {
                let rows = plane::<f32>(&frame, number);
                let middle = rows.len() / 2;
                for (x, y) in [(middle, middle), (middle + 3, middle - 2)] {
                    let at = Position {
                        frame: 0,
                        plane: number,
                        x,
                        y,
                    };
                    let (found, expected) = (rows[y][x], picture(at, scale));
                    assert!(
                        (found - expected).abs() < 0.06,
                        "{location:?} to {size}, {at:?}: {found} is not {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn resize_does_not_guess() {
    let kernel = ResizeKernel::Bilinear;
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    let resized = clip.clone().resize(8, 8, kernel).expect("a valid size");
    assert!(
        failure(&resized).contains("chroma location"),
        "it is unknown"
    );
    render(
        &clip.clone().resize(16, 12, kernel).expect("the same size"),
        0,
    );
    assert!(clip.resize(0, 8, kernel).is_err(), "no width");

    let info = info(SampleFormat::U8, PlaneLayout::Yuv420, 16, 12);
    let clip = with_field_order(info, FieldOrder::BottomFirst);
    let shorter = clip.clone().resize(16, 6, kernel).expect("a valid size");
    assert!(failure(&shorter).contains("interlaced"), "two moments");
    render(&clip.resize(8, 12, kernel).expect("a valid size"), 0);
}

/// Sharp edges everywhere, in every format and with every kernel.
#[test]
fn the_gpu_crops_and_resizes_the_same() {
    let kernels = [
        ResizeKernel::Point,
        ResizeKernel::Mean,
        ResizeKernel::Bilinear,
        ResizeKernel::Bicubic { b: 0.0, c: 0.5 },
        ResizeKernel::Lanczos { taps: 4 },
        ResizeKernel::Spline36,
    ];
    let samples = [
        SampleFormat::U8,
        SampleFormat::U10,
        SampleFormat::U12,
        SampleFormat::U16,
        SampleFormat::F32,
    ];
    let layouts = [
        PlaneLayout::Grey,
        PlaneLayout::Yuv420,
        PlaneLayout::Yuv422,
        PlaneLayout::Yuv444,
        PlaneLayout::Rgb,
    ];
    let mut properties = FrameProperties::default();
    properties.colour.chroma_location = ChromaLocation::Left;
    for (sample, layout) in samples.into_iter().zip(layouts) {
        let shape = FrameShape::new(sample, layout, 61, 47);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let max = sample.max_value().map_or(1.0, f32::from);
        let clip = revontulet_testkit::painted_clip(info, properties.clone(), move |at| {
            let mixed = (at.x * 7919 + at.y * 104_729 + at.plane * 31) % 1009;
            (mixed as f32 / 1008.0 * max).floor()
        });
        for kernel in kernels {
            for (width, height) in [(61, 90), (30, 47), (100, 100), (13, 9), (90, 20)] {
                let resized = clip.clone().resize(width, height, kernel);
                render_on_both(&resized.expect("a valid size"), 0);
            }
        }
        let cropped = clip.crop(2..58, 4..).expect("the edges are even");
        render_on_both(&cropped, 0);
    }
}

/// Filters that hand frames on do so on the GPU as well.
#[test]
fn frames_stay_on_the_gpu_between_filters() {
    let clip = generated(SampleFormat::U8, PlaneLayout::Yuv420);
    let mut colour = ColourDescription::default();
    colour.chroma_location = ChromaLocation::Left;
    let cropped = clip.crop(2.., ..).expect("the edge is even");
    let first = cropped.clone().trim(..4).expect("they exist");
    let joined = first.splice([cropped.trim(6..).expect("they exist")]);
    let coloured = joined.expect("the same format").set_colour(colour);
    let coloured = coloured.set_field_order(FieldOrder::Progressive);
    let resized = coloured.resize(20, 20, ResizeKernel::Bilinear);
    render_on_both(&resized.expect("a valid size"), 7);
}

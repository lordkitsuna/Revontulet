//! Planes, masks and blurring.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_filters::Blur;
use revontulet_filters::FiltersExt;
use revontulet_filters::MaskShape;
use revontulet_testkit::Position;

fn painted(shape: FrameShape, paint: impl Fn(Position) -> f32 + Send + Sync + 'static) -> Clip {
    let info = ClipInfo::try_new(shape, 2).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.colour.range = ColourRange::Full;
    revontulet_testkit::painted_clip(info, properties, paint)
}

/// Numbers up to 250 that look random.
fn noise(at: Position) -> f32 {
    let seed = at.x * 7919 + at.y * 104_729 + at.plane * 31 + at.frame * 1009 + at.x * at.y * 13;
    (seed % 251) as f32
}

/// The rows of a plane of frame 1.
fn rows<T: Sample + Into<f32>>(clip: &Clip, plane: usize) -> Vec<Vec<f32>> {
    let frame = revontulet_testkit::render_frame(clip, 1).expect("it renders");
    let range = frame.properties().colour.range;
    assert_eq!(range, ColourRange::Full, "the frame states what it did");
    let rows = frame.rows::<T>(plane).expect("the plane has this type");
    rows.map(|row| row.iter().map(|&at| at.into()).collect())
        .collect()
}

/// The same, after checking that the GPU makes the same.
fn made<T: Sample + Into<f32>>(clip: &Clip, plane: usize) -> Vec<Vec<f32>> {
    let tolerance = match clip.info().sample {
        SampleFormat::F32 => 1e-5,
        _ => 1.0,
    };
    revontulet_testkit::check_gpu(clip, tolerance);
    rows::<T>(clip, plane)
}

fn failure(clip: revontulet_api::Result<Clip>) -> String {
    clip.expect_err("not possible").to_string()
}

/// What `noise` gives, with the last sample repeated beyond the edges.
fn near(x: isize, y: isize, [width, height]: [usize; 2], plane: usize) -> f32 {
    noise(Position {
        x: x.clamp(0, width as isize - 1) as usize,
        y: y.clamp(0, height as isize - 1) as usize,
        frame: 1,
        plane,
    })
}

#[test]
fn planes_come_apart_and_together() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 35, 21);
    let clip = painted(shape, noise);
    let planes = [0, 1, 2].map(|plane| clip.clone().plane(plane).expect("it is there"));
    let second = made::<u8>(&planes[1], 0);
    assert_eq!((second[0].len(), second.len()), (18, 11));
    assert_eq!(second[7][9], near(9, 7, [18, 11], 1));
    let [y, u, v] = planes.clone();
    let joined = y
        .join_planes([u, v], PlaneLayout::Yuv420)
        .expect("they fit");
    for plane in 0..3 {
        assert_eq!(made::<u8>(&joined, plane), rows::<u8>(&clip, plane));
    }

    let error = failure(clip.plane(3));
    assert!(error.contains("it is 3, but the clip has 3"), "{error}");
    let [y, u, v] = planes;
    let error = failure(
        y.clone()
            .join_planes([u.clone(), v.clone()], PlaneLayout::Grey),
    );
    assert!(error.contains("Grey does not have three"), "{error}");
    let error = failure(y.join_planes([u, v], PlaneLayout::Yuv444));
    assert!(error.contains("18 by 11"), "{error}");
}

/// No colour is 0 in U and V, but a grey picture is not black there.
#[test]
fn planes_of_floats_keep_their_meaning() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv444, 16, 16);
    let clip = painted(shape, |at| [0.75, 0.0, -0.5][at.plane]);
    let planes = [0, 1, 2].map(|plane| clip.clone().plane(plane).expect("it is there"));
    for (plane, expected) in planes.iter().zip([0.75, 128.0 / 255.0, 0.5 / 255.0]) {
        assert!((made::<f32>(plane, 0)[3][3] - expected).abs() < 1e-5);
    }
    let [y, u, v] = planes;
    let joined = y
        .join_planes([u, v], PlaneLayout::Yuv444)
        .expect("they fit");
    for (plane, expected) in [(0, 0.75), (1, 0.0), (2, -0.5)] {
        assert!((made::<f32>(&joined, plane)[3][3] - expected).abs() < 1e-5);
    }
}

#[test]
fn a_mask_chooses_between_clips() {
    let shape = |layout| FrameShape::new(SampleFormat::U10, layout, 64, 32);
    let plain = |sample: f32| painted(shape(PlaneLayout::Yuv420), move |_| sample);
    // Black on the left, white on the right, and one grey column between them.
    let grey = |white: f32| {
        move |at: Position| match at.x.cmp(&31) {
            std::cmp::Ordering::Less => 0.0,
            std::cmp::Ordering::Equal => (white / 2.0).round(),
            std::cmp::Ordering::Greater => white,
        }
    };
    for (format, white) in [
        (SampleFormat::U8, 255.0),
        (SampleFormat::U10, 1023.0),
        (SampleFormat::U16, 65535.0),
    ] {
        let mask = FrameShape::new(format, PlaneLayout::Grey, 64, 32);
        let mask = painted(mask, grey(white));
        let merged = plain(100.0).merge(plain(900.0), mask).expect("they fit");
        let light = &made::<u16>(&merged, 0)[5];
        assert_eq!((light[30], light[32]), (100.0, 900.0), "{format:?}");
        assert!((light[31] - 500.0).abs() <= 2.0, "{}", light[31]);
        for plane in [1, 2] {
            let colour = &made::<u16>(&merged, plane)[5];
            assert_eq!((colour[13], colour[17]), (100.0, 900.0), "{format:?}");
            assert!((200.0..500.0).contains(&colour[15]), "{}", colour[15]);
        }
    }
    // Each plane has its own.
    let mask = painted(shape(PlaneLayout::Yuv420), |at| {
        [0.0, 1023.0, 0.0][at.plane]
    });
    let merged = plain(100.0).merge(plain(900.0), mask).expect("they fit");
    let samples = [0, 1, 2].map(|plane| made::<u16>(&merged, plane)[9][9]);
    assert_eq!(samples, [100.0, 900.0, 100.0]);
    // Without smaller planes nothing is scaled.
    let full = |sample: f32| painted(shape(PlaneLayout::Yuv444), move |_| sample);
    let mask = painted(shape(PlaneLayout::Grey), grey(1023.0));
    let merged = full(100.0).merge(full(900.0), mask).expect("they fit");
    let colour = &made::<u16>(&merged, 2)[5];
    assert_eq!((colour[30], colour[32]), (100.0, 900.0));

    // A mask of floats can go beyond black and white.
    let mask = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 64, 32);
    let mask = painted(mask, |at| if at.x < 32 { -1.0 } else { 2.0 });
    let merged = full(100.0).merge(full(900.0), mask).expect("they fit");
    let light = &made::<u16>(&merged, 0)[5];
    assert_eq!((light[30], light[32]), (100.0, 900.0));
    // How grey a mask is depends on its own format, which 16 bits tell exactly.
    let deep = FrameShape::new(SampleFormat::U16, PlaneLayout::Grey, 64, 32);
    let mask = painted(shape(PlaneLayout::Grey), |_| 512.0);
    let merged = painted(deep, |_| 0.0).merge(painted(deep, |_| 60_000.0), mask);
    let found = made::<u16>(&merged.expect("they fit"), 0)[5][5];
    assert!((found - 60_000.0 * 512.0 / 1023.0).abs() <= 1.0, "{found}");
    let shorter = ClipInfo::try_new(shape(PlaneLayout::Grey), 1).expect("a valid clip");
    let shorter = revontulet_testkit::generated_clip(shorter);
    let error = failure(full(1.0).merge(full(2.0), shorter));
    assert!(
        error.contains("mask") && error.contains("1 frames"),
        "{error}"
    );

    let small = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 32, 16);
    let error = failure(plain(1.0).merge(plain(2.0), painted(small, |_| 0.0)));
    assert!(
        error.contains("mask") && error.contains("32 by 16"),
        "{error}"
    );
    let error = failure(plain(1.0).merge(plain(2.0), full(0.0)));
    assert!(
        error.contains("mask") && error.contains("Yuv444"),
        "{error}"
    );
    let mask = painted(shape(PlaneLayout::Grey), |_| 0.0);
    let error = failure(plain(1.0).merge(full(2.0), mask));
    assert!(error.contains("other"), "{error}");
}

/// Whether a sample so far away counts.
fn is_in(shape: MaskShape, radius: isize, x: isize, y: isize) -> bool {
    let (far, near) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
    match shape {
        MaskShape::Square => far <= radius,
        MaskShape::Diamond => far + near <= radius,
        // Every second step also goes to the corners.
        _ => far <= radius && far + near <= radius + radius / 2,
    }
}

#[test]
fn masks_grow_and_shrink() {
    let size = [41, 23];
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, size[0], size[1]);
    for (form, radius) in [
        (MaskShape::Square, 1),
        (MaskShape::Square, 3),
        (MaskShape::Diamond, 1),
        (MaskShape::Diamond, 3),
        (MaskShape::Round, 1),
        (MaskShape::Round, 2),
        (MaskShape::Round, 5),
        (MaskShape::Square, 0),
    ] {
        let grown = painted(shape, noise).grow(radius, form).expect("valid");
        let shrunk = painted(shape, noise).shrink(radius, form).expect("valid");
        if radius > 0 {
            made::<u8>(&grown, 0);
            made::<u8>(&shrunk, 0);
        }
        let (grown, shrunk) = (rows::<u8>(&grown, 0), rows::<u8>(&shrunk, 0));
        let radius = radius as isize;
        for (y, (grown, shrunk)) in grown.iter().zip(&shrunk).enumerate() {
            for (x, (grown, shrunk)) in grown.iter().zip(shrunk).enumerate() {
                let (mut most, mut least) = (0.0_f32, 255.0_f32);
                for down in -radius..=radius {
                    for right in -radius..=radius {
                        if is_in(form, radius, right, down) {
                            let sample = near(x as isize + right, y as isize + down, size, 0);
                            (most, least) = (most.max(sample), least.min(sample));
                        }
                    }
                }
                let found = (*grown, *shrunk);
                assert_eq!(found, (most, least), "{form:?}, {radius}: {x}, {y}");
            }
        }
    }
    assert!(painted(shape, noise).grow(64, MaskShape::Round).is_ok());
    // Colours too.
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 40, 24);
    let grown = painted(shape, noise)
        .grow(1, MaskShape::Diamond)
        .expect("valid");
    let around = [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)];
    let around = around.map(|(x, y)| near(7 + x, 5 + y, [20, 12], 1));
    let most = around.into_iter().fold(0.0, f32::max);
    assert_eq!(made::<u8>(&grown, 1)[5][7], most);
    let error = failure(painted(shape, noise).grow(65, MaskShape::Square));
    assert!(error.contains("grow") && error.contains("65"), "{error}");
    let error = failure(painted(shape, noise).shrink(65, MaskShape::Square));
    assert!(error.contains("shrink"), "{error}");
}

fn weight(blur: Blur, distance: isize) -> f64 {
    match blur {
        Blur::Mean(reach) if distance.unsigned_abs() <= reach => 1.0,
        Blur::Gaussian(deviation) if distance.abs() as f64 <= 4.0 * f64::from(deviation) + 1.0 => {
            (-0.5 * (distance as f64 / f64::from(deviation)).powi(2)).exp()
        }
        Blur::Binomial(2) if distance.unsigned_abs() <= 2 => {
            [6.0, 4.0, 1.0][distance.unsigned_abs()]
        }
        Blur::Binomial(3) if distance.unsigned_abs() <= 3 => {
            [20.0, 15.0, 6.0, 1.0][distance.unsigned_abs()]
        }
        _ if distance == 0 => 1.0,
        _ => 0.0,
    }
}

#[test]
fn blurring_mixes_samples_around() {
    // The last one is smaller than the blur.
    for (size, across, down) in [
        ([41, 23], Blur::Mean(2), Blur::Mean(1)),
        ([41, 23], Blur::Gaussian(1.5), Blur::Gaussian(0.4)),
        ([41, 23], Blur::Gaussian(2.0), Blur::None),
        ([41, 23], Blur::Binomial(3), Blur::Binomial(2)),
        ([41, 23], Blur::Binomial(0), Blur::Mean(1)),
        ([41, 23], Blur::None, Blur::Mean(4)),
        ([5, 3], Blur::Mean(9), Blur::Gaussian(3.0)),
        ([1, 1], Blur::Mean(256), Blur::Gaussian(64.0)),
    ] {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, size[0], size[1]);
        let clip = painted(shape, |at| noise(at) / 255.0);
        let clip = clip.blur(across, down).expect("valid");
        let rows = made::<f32>(&clip, 0);
        for (y, row) in rows.iter().enumerate() {
            for (x, found) in row.iter().enumerate() {
                let (mut sum, mut total) = (0.0, 0.0);
                for below in -260..=260 {
                    let row = weight(down, below);
                    if row == 0.0 {
                        continue;
                    }
                    for right in -260..=260 {
                        let weight = row * weight(across, right);
                        let sample = near(x as isize + right, y as isize + below, size, 0);
                        sum += weight * f64::from(sample) / 255.0;
                        total += weight;
                    }
                }
                let found = f64::from(*found);
                let expected = sum / total;
                assert!(
                    (found - expected).abs() < 1e-4,
                    "{size:?}, {x}, {y}: {found}, {expected}"
                );
            }
        }
    }
}

#[test]
fn blurring_works_in_each_plane() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 40, 24);
    let clip = painted(shape, noise);
    let blurred = clip.clone().blur(Blur::Mean(1), Blur::None).expect("valid");
    for (plane, size) in [(0, [40, 24]), (2, [20, 12])] {
        let sum: f32 = [6, 7, 8].map(|x| near(x, 5, size, plane)).iter().sum();
        assert_eq!(made::<u8>(&blurred, plane)[5][7], (sum / 3.0).round());
    }
    // Neither does anything.
    let same = clip.clone().blur(Blur::Gaussian(0.0), Blur::Mean(0));
    assert_eq!(made::<u8>(&same.expect("valid"), 1), rows::<u8>(&clip, 1));
    for (across, down, argument) in [
        (Blur::Gaussian(-1.0), Blur::None, "across"),
        (Blur::Gaussian(f32::NAN), Blur::None, "across"),
        (Blur::None, Blur::Gaussian(64.5), "down"),
        (Blur::None, Blur::Mean(257), "down"),
        (Blur::None, Blur::Binomial(257), "down"),
    ] {
        let error = failure(clip.clone().blur(across, down));
        assert!(error.contains(argument), "{error}");
    }
}

#[test]
fn rows_of_interlaced_frames_stay_apart() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::BottomFirst;
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = revontulet_testkit::painted_clip(info, properties, noise);
    let mixed = [
        clip.clone().blur(Blur::None, Blur::Mean(1)),
        clip.clone().grow(1, MaskShape::Diamond),
        clip.clone().shrink(1, MaskShape::Square),
    ];
    for mixed in mixed {
        let mixed = mixed.expect("frames are only looked at later");
        let error = revontulet_testkit::render_frame(&mixed, 0).expect_err("interlaced");
        assert!(error.to_string().contains("interlaced"), "{error}");
        revontulet_testkit::check_gpu_refuses(&mixed, 0, "interlaced");
    }
    let across = clip.blur(Blur::Mean(1), Blur::None).expect("valid");
    revontulet_testkit::check_gpu(&across, 1.0);
}

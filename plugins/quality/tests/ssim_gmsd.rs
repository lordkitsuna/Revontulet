//! SSIM and GMSD against the formulas of their papers, worked out in the plainest way.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_quality::QualityExt;
use revontulet_testkit::Position;

type Measure = fn(Clip, Clip) -> Result<Clip>;

const MEASURES: [(&str, Measure); 2] = [
    ("ssim", |clip, original| clip.ssim(original)),
    ("gmsd", |clip, original| clip.gmsd(original)),
];

/// One plane of a picture, from 0 to 255.
struct Picture {
    size: [usize; 2],
    samples: Vec<f64>,
}

/// Slopes, edges and details. Those of the original if there is no `damage`.
fn sample(at: Position, damage: usize) -> f32 {
    let Position { frame, plane, x, y } = at;
    let slope = 40 + (3 * x + 2 * y + 30 * plane + 5 * frame) % 90;
    let squares = (x / 9 + y / 7) % 2 * 60;
    let detail = (x * x + 3 * y * y + x * y) % 23;
    // Only the right side is damaged.
    let noise = if damage > 0 && x > 12 {
        (x * 7919 + y * 104_729 + 13 * x * y + plane) % damage
    } else {
        0
    };
    (slope + squares + detail + noise).min(255) as f32
}

fn clip_of(info: &ClipInfo, paint: impl Fn(Position) -> f32 + Send + Sync + 'static) -> Clip {
    revontulet_testkit::painted_clip(info.clone(), FrameProperties::default(), paint)
}

fn info(sample: SampleFormat, layout: PlaneLayout, [width, height]: [usize; 2]) -> ClipInfo {
    ClipInfo::try_new(FrameShape::new(sample, layout, width, height), 2).expect("a valid clip")
}

/// A sample of 8 bits as that of a format: its value is `sample / 255` of the largest.
fn stored(sample: f32, info: &ClipInfo, plane: usize) -> f32 {
    match info.sample.max_value() {
        Some(most) => sample * (f32::from(most) / 255.0),
        None if plane > 0 && info.layout != PlaneLayout::Rgb => sample / 255.0 - 0.5,
        None => sample / 255.0,
    }
}

/// The damaged clip and the original.
fn clips(info: &ClipInfo, damage: usize) -> [Clip; 2] {
    [damage, 0].map(|damage| {
        let shape = info.clone();
        clip_of(info, move |at| stored(sample(at, damage), &shape, at.plane))
    })
}

/// The result of each plane of a frame.
fn results(measured: &Clip, frame: usize) -> Vec<f32> {
    let frames = revontulet_testkit::render_all(measured).expect("it renders");
    let frame = &frames[frame];
    let planes = 0..measured.info().plane_count();
    let result = |plane| frame.rows::<f32>(plane).expect("floats").next();
    planes
        .map(|plane| result(plane).expect("a row")[0])
        .collect()
}

impl Picture {
    fn new(size: [usize; 2], at: Position, damage: usize) -> Self {
        let mut samples = Vec::new();
        for y in 0..size[1] {
            for x in 0..size[0] {
                samples.push(f64::from(sample(Position { x, y, ..at }, damage)));
            }
        }
        Self { size, samples }
    }

    /// The last sample repeats beyond the edges.
    fn at(&self, x: isize, y: isize) -> f64 {
        let inside = |at: isize, side: usize| at.clamp(0, side as isize - 1) as usize;
        self.samples[inside(y, self.size[1]) * self.size[0] + inside(x, self.size[0])]
    }
}

/// Formulas 13 to 17 of the paper, with all 121 samples of each window.
fn plain_ssim(own: &Picture, original: &Picture) -> f64 {
    let mut weights = [[0.0; 11]; 11];
    let mut sum = 0.0;
    for (y, row) in weights.iter_mut().enumerate() {
        for (x, weight) in row.iter_mut().enumerate() {
            let square = (x as f64 - 5.0).powi(2) + (y as f64 - 5.0).powi(2);
            *weight = (-square / (2.0 * 1.5 * 1.5)).exp();
            sum += *weight;
        }
    }
    let [columns, rows] = own.size.map(|side| side - 10);
    let mut total = 0.0;
    for top in 0..rows {
        for left in 0..columns {
            let mean = |value: &dyn Fn(isize, isize) -> f64| {
                let mut mean = 0.0;
                for (y, row) in weights.iter().enumerate() {
                    for (x, weight) in row.iter().enumerate() {
                        mean += weight / sum * value((left + x) as isize, (top + y) as isize);
                    }
                }
                mean
            };
            let own_mean = mean(&|x, y| own.at(x, y));
            let other_mean = mean(&|x, y| original.at(x, y));
            let own_variance = mean(&|x, y| (own.at(x, y) - own_mean).powi(2));
            let other_variance = mean(&|x, y| (original.at(x, y) - other_mean).powi(2));
            let shared = mean(&|x, y| (own.at(x, y) - own_mean) * (original.at(x, y) - other_mean));
            let (first, second) = ((0.01 * 255.0_f64).powi(2), (0.03 * 255.0_f64).powi(2));
            total += (2.0 * own_mean * other_mean + first) * (2.0 * shared + second)
                / ((own_mean.powi(2) + other_mean.powi(2) + first)
                    * (own_variance + other_variance + second));
        }
    }
    total / (columns * rows) as f64
}

/// Formulas 1 to 6 of the paper, after halving the picture.
fn plain_gmsd(own: &Picture, original: &Picture) -> f64 {
    let halved = |picture: &Picture| {
        let size = picture.size.map(|side| side.div_ceil(2));
        let mut samples = Vec::new();
        for y in 0..size[1] as isize {
            for x in 0..size[0] as isize {
                let mut sum = 0.0;
                for (right, down) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    sum += picture.at(2 * x + right, 2 * y + down);
                }
                samples.push(sum / 4.0);
            }
        }
        Picture { size, samples }
    };
    let [own, original] = [halved(own), halved(original)];
    let gradient = |picture: &Picture, x: isize, y: isize| {
        let (mut across, mut down) = (0.0, 0.0);
        for beside in -1..=1 {
            across += (picture.at(x - 1, y + beside) - picture.at(x + 1, y + beside)) / 3.0;
            down += (picture.at(x + beside, y - 1) - picture.at(x + beside, y + 1)) / 3.0;
        }
        (across * across + down * down).sqrt()
    };
    let mut alike = Vec::new();
    for y in 0..own.size[1] as isize {
        for x in 0..own.size[0] as isize {
            let (one, other) = (gradient(&own, x, y), gradient(&original, x, y));
            alike.push((2.0 * one * other + 170.0) / (one * one + other * other + 170.0));
        }
    }
    let count = alike.len() as f64;
    let mean = alike.iter().sum::<f64>() / count;
    let squares = alike.iter().map(|alike| (alike - mean).powi(2));
    (squares.sum::<f64>() / count).sqrt()
}

fn check(info: &ClipInfo, damage: usize) {
    let plain = [plain_ssim, plain_gmsd];
    for ((name, measure), plain) in MEASURES.into_iter().zip(plain) {
        let [clip, original] = clips(info, damage);
        let measured = measure(clip, original).expect("valid");
        revontulet_testkit::check_gpu(&measured, 5e-6);
        for frame in 0..2 {
            for (plane, found) in results(&measured, frame).into_iter().enumerate() {
                let size = info.plane_size(plane).expect("the plane exists");
                let picture = |damage| {
                    let at = Position {
                        frame,
                        plane,
                        x: 0,
                        y: 0,
                    };
                    Picture::new([size.width, size.height], at, damage)
                };
                let expected = plain(&picture(damage), &picture(0));
                assert!(
                    (f64::from(found) - expected).abs() < 2e-6,
                    "{name} of {info:?}, damage {damage}, plane {plane}: {found}, not {expected}"
                );
            }
        }
    }
}

#[test]
fn results_are_those_of_the_papers() {
    for (layout, size) in [
        (PlaneLayout::Grey, [75, 41]),
        (PlaneLayout::Yuv420, [47, 38]),
        (PlaneLayout::Yuv422, [40, 23]),
        (PlaneLayout::Rgb, [31, 30]),
    ] {
        for damage in [2, 60] {
            check(&info(SampleFormat::U8, layout, size), damage);
        }
    }
    check(&info(SampleFormat::U8, PlaneLayout::Grey, [700, 24]), 20);
    check(&info(SampleFormat::U8, PlaneLayout::Grey, [24, 700]), 20);
}

#[test]
fn every_format_is_measured_alike() {
    // 255 goes into the largest value of 16 bits, but not of 10 and 12 bits.
    for sample in [SampleFormat::U16, SampleFormat::F32] {
        check(&info(sample, PlaneLayout::Yuv444, [36, 25]), 40);
        check(&info(sample, PlaneLayout::Rgb, [36, 25]), 40);
    }
    let of = |sample| {
        let [clip, original] = clips(&info(sample, PlaneLayout::Yuv420, [36, 26]), 40);
        MEASURES.map(|(_, measure)| {
            let measured = measure(clip.clone(), original.clone()).expect("valid");
            revontulet_testkit::check_gpu(&measured, 5e-6);
            results(&measured, 0)
        })
    };
    let expected = of(SampleFormat::U8);
    for sample in [SampleFormat::U10, SampleFormat::U12] {
        for (found, expected) in of(sample).iter().zip(&expected) {
            for (found, expected) in found.iter().zip(expected) {
                let distance = (found - expected).abs();
                assert!(distance < 0.002, "{sample:?}: {found}, not {expected}");
            }
        }
    }
}

#[test]
fn small_pictures_work() {
    check(&info(SampleFormat::U8, PlaneLayout::Grey, [11, 11]), 9);
    check(&info(SampleFormat::U8, PlaneLayout::Grey, [14, 11]), 90);
    let one = info(SampleFormat::U8, PlaneLayout::Yuv420, [1, 1]);
    let [clip, original] = clips(&one, 9);
    let measured = clip.gmsd(original).expect("valid");
    assert_eq!(results(&measured, 0), [0.0; 3], "one sample has no slopes");
    revontulet_testkit::check_gpu(&measured, 0.0);
}

#[test]
fn equal_pictures_are_perfect() {
    let info = info(SampleFormat::F32, PlaneLayout::Yuv420, [50, 34]);
    for ((name, measure), perfect) in MEASURES.into_iter().zip([1.0, 0.0]) {
        let [clip, original] = clips(&info, 0);
        let measured = measure(clip, original).expect("valid");
        assert_eq!(results(&measured, 1), [perfect; 3], "{name}");
        revontulet_testkit::check_gpu(&measured, 0.0);
    }
}

/// The formula with pictures of one brightness, which have no variance.
#[test]
fn far_apart_and_bright_pictures_keep_their_digits() {
    let shape = info(SampleFormat::F32, PlaneLayout::Grey, [26, 14]);
    let mut pairs = vec![
        (90.0 / 255.0, 234.0 / 255.0),
        (9.9, 10.0),
        (29.7, 30.0),
        (9.9e4, 1e5),
        (1e6, 1e6),
    ];
    pairs.extend((1..60).map(|level| (level as f32 * 2.5, level as f32 * 2.5)));
    for (one, other) in pairs {
        let flat = |level| clip_of(&shape, move |_| level);
        let measured = flat(one).ssim(flat(other)).expect("valid");
        let (first, second) = (f64::from(one), f64::from(other));
        let expected = (2.0 * first * second + 0.0001) / (first * first + second * second + 0.0001);
        let found = f64::from(results(&measured, 0)[0]);
        assert!((found - expected).abs() < 1e-6, "{one}, {other}: {found}");
        revontulet_testkit::check_gpu(&measured, 5e-6);
    }
    // With details of a thousandth.
    let bright = |damage| {
        clip_of(&shape, move |at| {
            50.0 * (1.0 + sample(at, damage) / 255_000.0)
        })
    };
    revontulet_testkit::check_gpu(&bright(90).ssim(bright(0)).expect("valid"), 5e-4);
}

/// The damage is the same everywhere, but for the sides.
#[test]
fn even_damage_has_hardly_any_deviation() {
    let shape = info(SampleFormat::U8, PlaneLayout::Grey, [640, 360]);
    let stripes = clip_of(&shape, |at| {
        if at.x.div_ceil(2) % 2 == 0 {
            0.0
        } else {
            255.0
        }
    });
    let black = clip_of(&shape, |_| 0.0);
    let measured = stripes.gmsd(black).expect("valid");
    revontulet_testkit::check_gpu(&measured, 5e-6);
}

#[test]
fn what_is_no_number_gives_none() {
    let info = info(SampleFormat::F32, PlaneLayout::Rgb, [40, 24]);
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 2e6] {
        // Samples weigh least in a corner. The others are the rest of a block of two by two.
        for place in [(0, 0), (39, 23), (7, 10), (6, 11)] {
            let good = clip_of(&info, |at| sample(at, 0) / 255.0);
            let damaged = clip_of(&info, move |at| {
                if at.plane == 1 && (at.x, at.y) == place {
                    bad
                } else {
                    sample(at, 20) / 255.0
                }
            });
            for (name, measure) in MEASURES {
                for clips in [[&good, &damaged], [&damaged, &good]] {
                    let [clip, original] = clips.map(Clip::clone);
                    let measured = measure(clip, original).expect("valid");
                    let results = results(&measured, 0);
                    assert!(
                        !results[0].is_nan() && results[1].is_nan() && !results[2].is_nan(),
                        "{name}, {bad} at {place:?}: {results:?}"
                    );
                    revontulet_testkit::check_gpu(&measured, 1e-5);
                }
            }
        }
    }
}

#[test]
fn a_result_has_the_time_of_its_frame() {
    let mut info = info(SampleFormat::U8, PlaneLayout::Yuv420, [32, 32]);
    info.frame_rate = Some(Rational::new(24, 1));
    let mut properties = FrameProperties::default();
    properties.timestamp = Some(Rational::new(7, 24));
    let clip = revontulet_testkit::painted_clip(info.clone(), properties, |_| 9.0);
    for (name, measure) in MEASURES {
        let measured = measure(clip.clone(), clips(&info, 0)[1].clone()).expect("valid");
        assert_eq!(measured.info().frame_rate, info.frame_rate, "{name}");
        let frames = revontulet_testkit::render_all(&measured).expect("it renders");
        let time = frames[0].properties().timestamp;
        assert_eq!(time, Some(Rational::new(7, 24)), "{name}");
        revontulet_testkit::check_gpu(&measured, 5e-6);
    }
}

#[test]
fn clips_that_cannot_be_compared_are_refused() {
    let clip = |layout, size| clips(&info(SampleFormat::U8, layout, size), 0)[1].clone();
    let good = || clip(PlaneLayout::Grey, [32, 32]);
    for (name, measure) in MEASURES {
        for other in [
            clip(PlaneLayout::Grey, [32, 33]),
            clip(PlaneLayout::Yuv444, [32, 32]),
        ] {
            let error = measure(good(), other).expect_err("they differ").to_string();
            assert!(
                error.contains(name) && error.contains("original"),
                "{error}"
            );
        }
    }
    // Planes 1 and 2 have 10 rows.
    let small = || clip(PlaneLayout::Yuv420, [32, 20]);
    let error = small().ssim(small()).expect_err("too small").to_string();
    assert!(error.contains("plane 1 is 16 by 10"), "{error}");
}

#[test]
fn interlaced_frames_are_refused() {
    let info = info(SampleFormat::U8, PlaneLayout::Grey, [32, 32]);
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = revontulet_testkit::painted_clip(info, properties, |_| 9.0);
    for (name, measure) in MEASURES {
        let measured = measure(clip.clone(), clip.clone()).expect("valid");
        let error = revontulet_testkit::render_all(&measured).expect_err("interlaced");
        assert!(error.to_string().contains("interlaced"), "{name}: {error}");
        revontulet_testkit::check_gpu_refuses(&measured, 0, "interlaced");
    }
}

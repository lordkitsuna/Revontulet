//! `steady_camera`, on pictures that shake in a known way.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_motion::Camera;
use revontulet_motion::CameraEdges;
use revontulet_motion::CameraSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionSearchSettings;
use revontulet_motion::SteadySettings;
use revontulet_testkit::Position;

const WIDTH: usize = 256;
const HEIGHT: usize = 160;
const FRAMES: usize = 30;
/// Another scene begins here.
const CUT: usize = 12;

/// How far the picture is moved in a frame, and turned in radians.
type Path = fn(usize) -> ([f32; 2], f32);

/// A number from 0 to 1 that looks random.
fn random(x: i64, y: i64) -> f32 {
    let mut hash = (x * 374_761_393 + y * 668_265_263) as u32;
    hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    ((hash ^ (hash >> 16)) & 0xffff) as f32 / 65_535.0
}

/// A smooth picture without a pattern, in steps of 8-bit video.
fn scene(x: f32, y: f32) -> f32 {
    let place = [x / 12.0, y / 12.0];
    let first = place.map(|at| at.floor() as i64);
    let soft = |at: f32| {
        let part = at - at.floor();
        part * part * (3.0 - 2.0 * part)
    };
    let [across, down] = place.map(soft);
    let row = |y| random(first[0], y) * (1.0 - across) + random(first[0] + 1, y) * across;
    30.0 + 190.0 * (row(first[1]) * (1.0 - down) + row(first[1] + 1) * down)
}

/// By up to 5 samples to each side, and a degree.
fn shaking(n: usize) -> ([f32; 2], f32) {
    let random = |seed| 2.0 * random(n as i64, seed) - 1.0;
    ([5.0 * random(3), 5.0 * random(9)], 0.017 * random(5))
}

fn panning(n: usize) -> ([f32; 2], f32) {
    ([2.7 * n as f32, 0.0], 0.0)
}

fn filmed(path: Path) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, WIDTH, HEIGHT);
    let paint = move |at: Position| {
        let ratio = if at.plane == 0 { 1.0 } else { 2.0 };
        let ([right, down], turn) = path(at.frame);
        let x = (at.x as f32 + 0.5) * ratio - WIDTH as f32 / 2.0;
        let y = (at.y as f32 + 0.5) * ratio - HEIGHT as f32 / 2.0;
        let (sine, cosine) = turn.sin_cos();
        let (x, y) = (cosine * x - sine * y + right, sine * x + cosine * y + down);
        if at.frame < CUT {
            0.5 * scene(x, y)
        } else {
            scene(x + 5000.0, y)
        }
    };
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), paint)
}

fn camera(clip: &Clip) -> Camera {
    let mut search = MotionSearchSettings::default();
    (search.block_size, search.overlap) = (16, 0);
    let motion = clip.clone().find_motion(&search).expect("valid");
    let camera = clip
        .clone()
        .find_camera(&motion, &CameraSettings::default());
    camera.expect("valid")
}

fn steadied(clip: &Clip, change: impl FnOnce(&mut SteadySettings)) -> Clip {
    let mut settings = SteadySettings::default();
    change(&mut settings);
    let made = clip.clone().steady_camera(&camera(clip), &settings);
    made.expect("the settings are valid")
}

fn frames(clip: &Clip) -> Vec<Frame> {
    revontulet_testkit::render_all(clip).expect("it renders")
}

/// How much two frames differ on average, away from the edges.
fn distance(first: &Frame, second: &Frame, plane: usize) -> f32 {
    const EDGE: usize = 12;
    let [first, second] = [first, second].map(|frame| {
        let rows = frame.rows::<u8>(plane).expect("8 bits");
        rows.collect::<Vec<_>>()
    });
    let (mut sum, mut count) = (0_u32, 0);
    for (first, second) in first
        .iter()
        .zip(&second)
        .skip(EDGE)
        .take(first.len() - 2 * EDGE)
    {
        let pairs = first
            .iter()
            .zip(*second)
            .skip(EDGE)
            .take(first.len() - 2 * EDGE);
        for (first, second) in pairs {
            sum += u32::from(first.abs_diff(*second));
            count += 1;
        }
    }
    sum as f32 / count as f32
}

/// How much each frame differs from the next, on average over these frames.
fn change(frames: &[Frame], within: Range<usize>, plane: usize) -> f32 {
    let count = within.len() as f32;
    let changes = within.map(|n| distance(&frames[n], &frames[n + 1], plane));
    changes.sum::<f32>() / count
}

#[test]
fn shaking_goes_and_colours_follow() {
    let clip = filmed(shaking);
    let made = frames(&steadied(&clip, |_| {}));
    let source = frames(&clip);
    for plane in [0, 1] {
        // Where scenes begin and end, fewer frames say how the camera moves.
        for (within, most) in [(0..CUT - 1, 0.45), (3..8, 0.3), (18..23, 0.3)] {
            let before = change(&source, within.clone(), plane);
            let after = change(&made, within.clone(), plane);
            assert!(
                after < most * before,
                "{plane}, {within:?}: {before}, {after}"
            );
        }
    }
    let cut = distance(&made[CUT - 1], &made[CUT], 0);
    assert!(cut > 25.0, "the scenes stay apart: {cut}");
}

#[test]
fn more_frames_make_it_steadier() {
    let clip = filmed(shaking);
    let change = |frames_around| {
        let made = steadied(&clip, |settings| settings.frames = frames_around);
        change(&frames(&made), 19..23, 0)
    };
    let changes = [1, 3, 9].map(change);
    assert!(changes[1] < 0.8 * changes[0], "{changes:?}");
    assert!(changes[2] < 0.8 * changes[1], "{changes:?}");
}

/// From the first frame of a scene to its last.
#[test]
fn an_even_movement_stays() {
    let clip = filmed(panning);
    let made = frames(&steadied(&clip, |_| {}));
    for (n, (made, source)) in made.iter().zip(&frames(&clip)).enumerate() {
        let off = distance(made, source, 0);
        assert!(off < 0.5, "{n}: {off}");
    }
}

/// The first scene stands still and the second one moves, so each would drag the other along.
#[test]
fn scenes_have_nothing_to_do_with_each_other() {
    let clip = filmed(|n| ([if n < CUT { 0.0 } else { 6.0 * n as f32 }, 0.0], 0.0));
    let made = frames(&steadied(&clip, |_| {}));
    for (n, (made, source)) in made.iter().zip(&frames(&clip)).enumerate() {
        let off = distance(made, source, 0);
        assert!(off < 0.5, "{n}: {off}");
    }
}

/// So large that `find_camera` follows it in some frames.
#[test]
fn a_large_thing_that_passes_does_not_drag_the_picture_along() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 24).expect("a valid clip");
    let paint = |at: Position| {
        let (x, y) = (at.x as f32, at.y as f32);
        let thing = x - 24.0 * at.frame as f32 + 190.0;
        if (0.0..180.0).contains(&thing) {
            scene(thing + 900.0, y)
        } else {
            scene(x, y)
        }
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = frames(&steadied(&clip, |_| {}));
    for (n, (made, source)) in made.iter().zip(&frames(&clip)).enumerate() {
        let off = distance(made, source, 0);
        assert!(off < 2.0, "{n}: {off}");
    }
}

#[test]
fn no_place_moves_farther_than_allowed() {
    let clip = filmed(shaking);
    let same = steadied(&clip, |settings| settings.most_shift = 0.0);
    let source = frames(&clip);
    for (n, (made, source)) in frames(&same).iter().zip(&source).enumerate() {
        assert_eq!(
            revontulet_testkit::first_difference(made, source),
            None,
            "{n}"
        );
    }
    let change = |most| {
        let made = steadied(&clip, |settings| settings.most_shift = most);
        change(&frames(&made), 18..23, 0)
    };
    let [little, much] = [1.0, 32.0].map(change);
    let before = self::change(&source, 18..23, 0);
    assert!(
        little < 0.98 * before && much < 0.6 * little,
        "{before}, {little}, {much}"
    );
}

#[test]
fn edges_are_filled_as_asked() {
    let clip = filmed(shaking);
    let source = frames(&clip);
    let [repeated, current] = [CameraEdges::Repeat, CameraEdges::Current]
        .map(|edges| frames(&steadied(&clip, |settings| settings.beyond_edges = edges)));
    let corner = |frame: &Frame| frame.rows::<u8>(0).expect("8 bits").next().expect("a row")[0];
    let mut differing = 0;
    for n in 0..FRAMES {
        assert!(
            distance(&repeated[n], &current[n], 0) < 0.01,
            "{n}: the middle is the same"
        );
        if corner(&repeated[n]) != corner(&current[n]) {
            assert_eq!(corner(&current[n]), corner(&source[n]), "{n}");
            differing += 1;
        }
    }
    assert!(differing > FRAMES / 4, "{differing}");
}

#[test]
fn the_gpu_steadies_as_the_cpu_does() {
    for edges in [CameraEdges::Repeat, CameraEdges::Current] {
        let made = steadied(&filmed(shaking), |settings| settings.beyond_edges = edges);
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn a_clip_can_be_one_frame() {
    let shape = FrameShape::new(SampleFormat::U16, PlaneLayout::Grey, 32, 32);
    let clip = revontulet_testkit::generated_clip(ClipInfo::try_new(shape, 1).expect("valid"));
    let made = steadied(&clip, |_| {});
    let difference = revontulet_testkit::first_difference(&frames(&made)[0], &frames(&clip)[0]);
    assert_eq!(difference, None);
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = filmed(shaking);
    let camera = camera(&clip);
    let refused = |clip: &Clip, change: fn(&mut SteadySettings), part: &str| {
        let mut settings = SteadySettings::default();
        change(&mut settings);
        let error = clip.clone().steady_camera(&camera, &settings);
        let error = error.expect_err("it cannot be done").to_string();
        assert!(error.contains(part), "{error}");
    };
    refused(
        &clip,
        |settings| settings.frames = 0,
        "steady_camera: invalid frames",
    );
    refused(
        &clip,
        |settings| settings.frames = 61,
        "steady_camera: invalid frames",
    );
    refused(
        &clip,
        |settings| settings.most_shift = -1.0,
        "steady_camera: invalid most_shift",
    );
    refused(
        &clip,
        |settings| settings.most_shift = f32::NAN,
        "steady_camera: invalid most_shift",
    );
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 32, 32);
    let other = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let other = revontulet_testkit::generated_clip(other);
    refused(&other, |_| {}, "steady_camera: invalid camera");

    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let info = clip.info().clone();
    let interlaced = revontulet_testkit::painted_clip(info, properties, |_| 9.0);
    let made = interlaced.steady_camera(&camera, &SteadySettings::default());
    let made = made.expect("the size fits");
    let error = revontulet_testkit::render_frame(&made, 3).expect_err("it holds two moments");
    assert!(error.to_string().contains("steady") && error.to_string().contains("interlaced"));
    revontulet_testkit::check_gpu_refuses(&made, 3, "interlaced");
}

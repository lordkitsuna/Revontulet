//! The movement of the camera, on pictures whose movement is known.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourRange;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_motion::Camera;
use revontulet_motion::CameraCompensateSettings;
use revontulet_motion::CameraEdges;
use revontulet_motion::CameraMoves;
use revontulet_motion::CameraSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionSearchSettings;
use revontulet_testkit::Position;

const WIDTH: usize = 320;
const HEIGHT: usize = 192;

/// What the camera does from each frame to the next.
#[derive(Clone, Copy, Debug)]
struct Path {
    shift: [f32; 2],
    /// In radians.
    turn: f32,
    size: f32,
}

const SHAKING: Path = Path {
    shift: [2.3, -1.6],
    turn: 0.0,
    size: 1.0,
};
const TURNING: Path = Path {
    shift: [2.3, -1.6],
    turn: 0.015,
    size: 1.01,
};

/// A number from 0 to 1 that looks random.
fn random(x: i64, y: i64) -> f32 {
    let mut hash = (x * 374_761_393 + y * 668_265_263) as u32;
    hash = (hash ^ (hash >> 13)).wrapping_mul(1_274_126_177);
    ((hash ^ (hash >> 16)) & 0xffff) as f32 / 65_535.0
}

/// A smooth picture without a pattern, in steps of 8-bit video.
fn scene(x: f32, y: f32, plane: usize) -> f32 {
    const SPOT: f32 = 12.0;
    let place = [x / SPOT + 1000.0 * plane as f32, y / SPOT];
    let first = place.map(|at| at.floor() as i64);
    let soft = |at: f32| {
        let part = at - at.floor();
        part * part * (3.0 - 2.0 * part)
    };
    let [across, down] = place.map(soft);
    let row = |y| random(first[0], y) * (1.0 - across) + random(first[0] + 1, y) * across;
    30.0 + 190.0 * (row(first[1]) * (1.0 - down) + row(first[1] + 1) * down)
}

impl Path {
    /// Which place of the scene a place shows, from the middle of the picture.
    fn shown(self, [x, y]: [f32; 2], frame: usize) -> [f32; 2] {
        let frame = frame as f32;
        let (sine, cosine) = (self.turn * frame).sin_cos();
        let size = self.size.powf(frame);
        [
            size * (cosine * x - sine * y) + self.shift[0] * frame,
            size * (sine * x + cosine * y) + self.shift[1] * frame,
        ]
    }
}

/// What there is besides the scene, at a place in samples of the first plane and in a frame.
type Things = fn([f32; 2], usize) -> Option<f32>;

/// A box that covers a tenth of the picture and moves by itself.
fn a_box([x, y]: [f32; 2], frame: usize) -> Option<f32> {
    let left = 40.0 + 9.0 * frame as f32;
    let is_box = (left..left + 96.0).contains(&x) && (60.0..124.0).contains(&y);
    is_box.then(|| scene(3.0 * (x - left), y, 3))
}

fn ratios(layout: PlaneLayout, plane: usize) -> [usize; 2] {
    match layout {
        PlaneLayout::Yuv420 if plane > 0 => [2, 2],
        PlaneLayout::Yuv422 if plane > 0 => [2, 1],
        _ => [1, 1],
    }
}

/// The scene through the camera.
fn filmed(sample: SampleFormat, layout: PlaneLayout, path: Path) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    filmed_with(shape, FrameProperties::default(), path, a_box)
}

fn filmed_with(shape: FrameShape, stated: FrameProperties, path: Path, things: Things) -> Clip {
    let step = step(shape.sample);
    let paint = move |at: Position| {
        let ratio = ratios(shape.layout, at.plane);
        let [x, y] = [at.x * ratio[0], at.y * ratio[1]].map(|at| at as f32);
        let place = [x + 0.5 * ratio[0] as f32, y + 0.5 * ratio[1] as f32];
        if let Some(thing) = things(place, at.frame) {
            return thing * step;
        }
        let middle = [shape.width as f32 / 2.0, shape.height as f32 / 2.0];
        let place = [place[0] - middle[0], place[1] - middle[1]];
        let [x, y] = path.shown(place, at.frame);
        scene(x, y, at.plane) * step
    };
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    revontulet_testkit::painted_clip(info, stated, paint)
}

fn step(sample: SampleFormat) -> f32 {
    sample
        .max_value()
        .map_or(1.0 / 255.0, |most| (f32::from(most) + 1.0) / 256.0)
}

/// How many samples the camera that was found in `clip` is off at most, between frames 1 and 0.
fn error(clip: &Clip, moves: CameraMoves, path: Path) -> f32 {
    // Its samples say where they are.
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv444, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let paint = |at: Position| [at.x as f32, at.y as f32, 0.0][at.plane];
    let places = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let camera = camera(clip, moves, 0.25);
    let settings = CameraCompensateSettings::default();
    let made = places
        .compensate_camera(&camera, &settings)
        .expect("the size fits");
    let made = render(&made, 1);
    let (right, down) = (numbers(&made, 0), numbers(&made, 1));
    let middle = [WIDTH as f32 / 2.0 - 0.5, HEIGHT as f32 / 2.0 - 0.5];
    let mut most: f32 = 0.0;
    for (at, (right, down)) in right.iter().zip(&down).enumerate() {
        let (x, y) = (at % WIDTH, at / WIDTH);
        if !(16..WIDTH - 16).contains(&x) || !(16..HEIGHT - 16).contains(&y) {
            continue;
        }
        let place = [x as f32 - middle[0], y as f32 - middle[1]];
        let shown = path.shown(place, 1);
        let off = (right - middle[0] - shown[0]).hypot(down - middle[1] - shown[1]);
        assert!(!off.is_nan(), "a place is a number");
        most = most.max(off);
    }
    most
}

fn grey(sample: SampleFormat) -> FrameShape {
    FrameShape::new(sample, PlaneLayout::Grey, WIDTH, HEIGHT)
}

fn camera(clip: &Clip, moves: CameraMoves, share: f32) -> Camera {
    let mut search = MotionSearchSettings::default();
    (search.block_size, search.overlap) = (16, 0);
    let motion = clip.clone().find_motion(&search).expect("valid");
    let mut settings = CameraSettings::default();
    (settings.moves, settings.share) = (moves, share);
    let camera = clip.clone().find_camera(&motion, &settings);
    camera.expect("valid")
}

fn compensated(clip: &Clip, moves: CameraMoves, offset: isize, edges: CameraEdges) -> Clip {
    let mut settings = CameraCompensateSettings::default();
    (settings.offset, settings.beyond_edges) = (offset, edges);
    let camera = camera(clip, moves, 0.25);
    let made = clip.clone().compensate_camera(&camera, &settings);
    made.expect("the clip is the one that was searched")
}

fn numbers(frame: &Frame, plane: usize) -> Vec<f32> {
    fn of<T: Sample + Into<f32>>(frame: &Frame, plane: usize) -> Vec<f32> {
        let rows = frame.rows::<T>(plane).expect("the right type");
        rows.flatten().map(|&number| number.into()).collect()
    }
    match frame.shape().sample {
        SampleFormat::U8 => of::<u8>(frame, plane),
        SampleFormat::F32 => of::<f32>(frame, plane),
        _ => of::<u16>(frame, plane),
    }
}

/// How far two frames differ on average, in steps of 8-bit video, away from the edges and from
/// where the box ever is.
fn distance(a: &Frame, b: &Frame, plane: usize) -> f32 {
    let size = a.shape().plane_size(plane).expect("a plane");
    let ratio = [WIDTH / size.width, HEIGHT / size.height];
    let step = step(a.shape().sample);
    let (a, b) = (numbers(a, plane), numbers(b, plane));
    let (mut sum, mut count) = (0.0, 0);
    for (at, (a, b)) in a.iter().zip(&b).enumerate() {
        let (x, y) = (at % size.width * ratio[0], at / size.width * ratio[1]);
        let is_inside = (16..WIDTH - 16).contains(&x) && (16..HEIGHT - 16).contains(&y);
        let is_box = (16..180).contains(&x) && (44..140).contains(&y);
        if is_inside && !is_box {
            sum += (a - b).abs();
            count += 1;
        }
    }
    sum / count as f32 / step
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

#[test]
fn another_frame_is_seen_from_here() {
    for (path, moves) in [
        (SHAKING, CameraMoves::Shift),
        (SHAKING, CameraMoves::All),
        (TURNING, CameraMoves::All),
    ] {
        let clip = filmed(SampleFormat::U16, PlaneLayout::Yuv420, path);
        for offset in [-1, 1] {
            let made = render(&compensated(&clip, moves, offset, CameraEdges::Repeat), 1);
            let current = render(&clip, 1);
            let other = render(&clip, 1_usize.saturating_add_signed(offset));
            for plane in 0..3 {
                let (before, after) = (
                    distance(&other, &current, plane),
                    distance(&made, &current, plane),
                );
                assert!(before > 5.0, "{path:?}, {plane}: {before}");
                assert!(
                    after < 0.15,
                    "{path:?}, {moves:?}, {offset}, {plane}: {after}"
                );
            }
        }
    }
}

#[test]
fn colours_of_other_sizes_follow() {
    let clip = filmed(SampleFormat::U8, PlaneLayout::Yuv422, TURNING);
    let made = compensated(&clip, CameraMoves::All, 1, CameraEdges::Repeat);
    let off = distance(&render(&made, 1), &render(&clip, 1), 1);
    assert!(off < 0.4, "{off}");
}

/// The upper part of the picture has nothing in it, as a clear sky, or only some noise.
#[test]
fn flat_areas_have_no_say() {
    let clear: Things = |[_, y], _| (y < 128.0).then_some(180.0);
    let noisy: Things = |[x, y], frame| {
        let noise = random(x as i64 + 5000 * frame as i64, y as i64);
        (y < 128.0).then_some(180.0 + 3.0 * noise)
    };
    for (path, moves) in [
        (SHAKING, CameraMoves::Shift),
        (SHAKING, CameraMoves::All),
        (TURNING, CameraMoves::All),
    ] {
        for (sky, most) in [(clear, 0.1), (noisy, 0.15)] {
            let stated = FrameProperties::default();
            let clip = filmed_with(grey(SampleFormat::U8), stated, path, sky);
            let off = error(&clip, moves, path);
            assert!(off < most, "{path:?}, {moves:?}: {off}");
        }
    }
}

/// Five things that cover most of the picture, and move each in its own way.
#[test]
fn many_things_do_not_pull_the_camera_away() {
    let strips: Things = |[x, y], frame| {
        let strip = (x / 40.0) as usize;
        let by = [
            [4.8, 0.9],
            [-0.2, -4.1],
            [6.3, -1.6],
            [2.3, 3.4],
            [-1.7, 1.4],
        ];
        let [right, down] = by.get(strip)?.map(|by: f32| by * frame as f32);
        Some(scene(x + right, y + down, 5 + strip))
    };
    let stated = FrameProperties::default();
    let clip = filmed_with(grey(SampleFormat::U8), stated, SHAKING, strips);
    for moves in [CameraMoves::Shift, CameraMoves::All] {
        let off = error(&clip, moves, SHAKING);
        assert!(off < 0.12, "{moves:?}: {off}");
    }
}

#[test]
fn a_sample_that_is_no_number_changes_little() {
    for number in [f32::NAN, f32::INFINITY, 1e30] {
        let stated = FrameProperties::default();
        let things: Things = match number {
            number if number.is_nan() => {
                |at, n| (at == [100.5, 90.5] && n == 1).then_some(f32::NAN)
            }
            f32::INFINITY => |at, n| (at == [100.5, 90.5] && n == 1).then_some(f32::INFINITY),
            _ => |at, n| (at == [100.5, 90.5] && n == 1).then_some(1e30),
        };
        let clip = filmed_with(grey(SampleFormat::F32), stated, SHAKING, things);
        let off = error(&clip, CameraMoves::All, SHAKING);
        assert!(off < 0.1, "{number}: {off}");
    }
}

/// Shows frame `n` of its input `n`.
struct Joined(ClipInfo);

impl Filter for Joined {
    fn name(&self) -> &'static str {
        "joined"
    }

    fn output(&self) -> &ClipInfo {
        &self.0
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(n, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(n, n)?.clone())
    }
}

#[test]
fn frames_of_other_colours_are_not_shown() {
    let clips = (0..3).map(|n| {
        let mut stated = FrameProperties::default();
        if n == 2 {
            stated.colour.range = ColourRange::Full;
        }
        filmed_with(grey(SampleFormat::U8), stated, SHAKING, a_box)
    });
    let clips: Vec<Clip> = clips.collect();
    let info = clips[0].info().clone();
    let mixed = Clip::from_filter(clips, Joined(info));
    // The camera is known, from a clip whose frames all state the same.
    let known = camera(
        &filmed(SampleFormat::U8, PlaneLayout::Grey, SHAKING),
        CameraMoves::Shift,
        0.25,
    );
    let mut settings = CameraCompensateSettings::default();
    settings.offset = 1;
    let made = mixed
        .clone()
        .compensate_camera(&known, &settings)
        .expect("the size fits");
    let is_same = |n| numbers(&render(&made, n), 0) == numbers(&render(&mixed, n), 0);
    assert!(!is_same(0), "the next frame states the same");
    assert!(is_same(1), "the next frame states other colours");
    revontulet_testkit::check_gpu(&made, 1.0);
}

#[test]
fn small_pictures_and_single_frames_work() {
    for (width, height, frames) in [(1, 1, 1), (3, 50, 2), (200, 5, 2), (34, 34, 1)] {
        let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, width, height);
        let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
        let paint = |at: Position| scene(at.x as f32 + 2.0 * at.frame as f32, at.y as f32, 0);
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
        let made = compensated(&clip, CameraMoves::All, 1, CameraEdges::Repeat);
        revontulet_testkit::check_gpu(&made, 1.0);
    }
}

#[test]
fn a_turn_is_no_shift() {
    let clip = filmed(SampleFormat::U8, PlaneLayout::Grey, TURNING);
    let settings = CameraCompensateSettings::default();
    let off = |share| {
        let camera = camera(&clip, CameraMoves::Shift, share);
        let made = clip
            .clone()
            .compensate_camera(&camera, &settings)
            .expect("valid");
        distance(&render(&made, 1), &render(&clip, 1), 0)
    };
    // With a small share, the best shift is taken, which is off at the edges. With a large one,
    // the movement is unknown, and the current frame shown.
    assert!(off(0.0) > 1.5, "{}", off(0.0));
    assert_eq!(off(1.0), 0.0);
}

#[test]
fn the_gpu_moves_frames_as_the_cpu_does() {
    for (sample, layout) in [
        (SampleFormat::U8, PlaneLayout::Yuv420),
        (SampleFormat::U10, PlaneLayout::Yuv422),
        (SampleFormat::F32, PlaneLayout::Yuv444),
    ] {
        for edges in [CameraEdges::Repeat, CameraEdges::Current] {
            let clip = filmed(sample, layout, TURNING);
            let made = compensated(&clip, CameraMoves::All, 1, edges);
            let tolerance = if sample == SampleFormat::F32 {
                2e-4
            } else {
                1.0
            };
            revontulet_testkit::check_gpu(&made, tolerance);
        }
    }
}

#[test]
fn edges_show_what_was_asked_for() {
    let clip = filmed(SampleFormat::F32, PlaneLayout::Grey, SHAKING);
    let current = numbers(&render(&clip, 1), 0);
    let [repeated, own] = [CameraEdges::Repeat, CameraEdges::Current].map(|edges| {
        let made = compensated(&clip, CameraMoves::Shift, 1, edges);
        numbers(&render(&made, 1), 0)
    });
    // The next frame lies 2.3 samples to the right and 1.6 up, so its left columns and lower rows
    // are missing.
    let mut missing = 0;
    for (at, own) in own.iter().enumerate() {
        let (x, y) = (at % WIDTH, at / WIDTH);
        if x < 2 || y >= HEIGHT - 1 {
            assert_eq!(*own, current[at], "{x}, {y}");
            missing += usize::from(repeated[at] != current[at]);
        } else if x > 3 && y < HEIGHT - 3 {
            assert_eq!(*own, repeated[at], "{x}, {y}");
        }
    }
    assert!(missing > 100, "{missing} samples differ by the setting");
}

#[test]
fn without_a_known_movement_the_frame_stays() {
    // Three scenes that have nothing in common.
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let paint = |at: Position| {
        let scale = [1.0, 4.7, 2.9][at.frame];
        scene(at.x as f32 * scale, at.y as f32 * scale, at.frame)
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = compensated(&clip, CameraMoves::All, 1, CameraEdges::Repeat);
    revontulet_testkit::check_gpu(&made, 0.0);
    // The last frame has no next one.
    for n in 0..3 {
        assert_eq!(
            numbers(&render(&made, n), 0),
            numbers(&render(&clip, n), 0),
            "{n}"
        );
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let clip = filmed(SampleFormat::U8, PlaneLayout::Grey, SHAKING);
    let motion = clip.clone().find_motion(&MotionSearchSettings::default());
    let motion = motion.expect("valid");
    for share in [-0.1, 1.1, f32::NAN] {
        let mut settings = CameraSettings::default();
        settings.share = share;
        let error = clip
            .clone()
            .find_camera(&motion, &settings)
            .expect_err("it is out of range");
        assert!(error.to_string().contains("share"), "{error}");
    }
    let settings = CameraSettings::default();
    let camera = clip.clone().find_camera(&motion, &settings).expect("valid");
    let mut settings = CameraCompensateSettings::default();
    settings.offset = 2;
    let error = clip.clone().compensate_camera(&camera, &settings);
    let error = error.expect_err("only one frame was searched").to_string();
    assert!(error.contains("offset"), "{error}");
    let other = ClipInfo::try_new(
        FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 8),
        3,
    );
    let other = revontulet_testkit::generated_clip(other.expect("a valid clip"));
    let error = other.compensate_camera(&camera, &CameraCompensateSettings::default());
    let error = error.expect_err("it has another size").to_string();
    assert!(error.contains("invalid camera:"), "{error}");

    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let interlaced = revontulet_testkit::painted_clip(info, properties, |_| 0.0);
    // The motion can come from another clip.
    let own = interlaced
        .clone()
        .find_camera(&motion, &CameraSettings::default());
    let settings = CameraCompensateSettings::default();
    let made = clip
        .compensate_camera(&own.expect("the size fits"), &settings)
        .expect("valid");
    let error = revontulet_testkit::render_frame(&made, 1).expect_err("it holds two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 1, "interlaced");
    let made = interlaced
        .compensate_camera(&camera, &settings)
        .expect("the size fits");
    let error = revontulet_testkit::render_frame(&made, 1).expect_err("it holds two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
    revontulet_testkit::check_gpu_refuses(&made, 1, "interlaced");
}

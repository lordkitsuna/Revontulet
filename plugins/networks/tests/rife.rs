//! `rife` and networks that take several frames, with a tiny network that has the steps of RIFE.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_networks::NetworkInputs;
use revontulet_networks::NetworkModel;
use revontulet_networks::NetworkPlane;
use revontulet_networks::NetworksExt;
use revontulet_networks::RifeRate;
use revontulet_networks::RifeSettings;

const WIDTH: usize = 35;
const HEIGHT: usize = 21;

fn info(layout: PlaneLayout, width: usize, frame_count: usize) -> ClipInfo {
    let shape = FrameShape::new(SampleFormat::F32, layout, width, HEIGHT);
    let mut info = ClipInfo::try_new(shape, frame_count).expect("a valid clip");
    info.frame_rate = Some(Rational::new(24, 1));
    info
}

/// The same pictures as in `scripts/gen-test-networks.py`.
fn clip(layout: PlaneLayout, width: usize, frame_count: usize) -> Clip {
    let mut properties = FrameProperties::default();
    properties.duration = Some(Rational::new(1, 24));
    revontulet_testkit::painted_clip(info(layout, width, frame_count), properties, |at| {
        let number = at.x * 7 + at.y * 13 + at.x * at.y + at.plane * 29 + at.frame * 20;
        (number % 64) as f32 / 63.0 * 1.2 - 0.1
    })
}

fn frames(frame_count: usize) -> Clip {
    clip(PlaneLayout::Rgb, WIDTH, frame_count)
}

fn model(name: &str) -> NetworkModel {
    NetworkModel::open(format!("tests/data/{name}.onnx")).expect("a good file")
}

fn settings(times: Rational, scene_change: f32) -> RifeSettings {
    let mut settings = RifeSettings::default();
    settings.rate = RifeRate::Times(times);
    settings.scene_change = scene_change;
    settings
}

/// Two clips of one frame, one after the other.
struct Joined(ClipInfo);

impl Filter for Joined {
    fn name(&self) -> &'static str {
        "joined"
    }

    fn output(&self) -> &ClipInfo {
        &self.0
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(n, 0);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        inputs.get(n, 0).cloned()
    }
}

fn twice() -> RifeSettings {
    settings(Rational::new(2, 1), 1.0)
}

fn samples(clip: &Clip, n: usize) -> Vec<f32> {
    let frame: Frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    (0..3)
        .flat_map(|plane| {
            let rows = frame.rows::<f32>(plane).expect("they are floats");
            rows.flatten().copied().collect::<Vec<_>>()
        })
        .collect()
}

fn largest_difference(one: &[f32], other: &[f32]) -> f32 {
    assert_eq!(one.len(), other.len(), "both have the same size");
    let differences = one
        .iter()
        .zip(other)
        .map(|(one, other)| (one - other).abs());
    differences.fold(0.0, f32::max)
}

/// What the script made of the first two frames.
fn expected() -> Vec<f32> {
    let bytes = std::fs::read("tests/data/steps_between.f32").expect("the file is there");
    let (numbers, _) = bytes.as_chunks::<4>();
    numbers
        .iter()
        .map(|&bytes| f32::from_le_bytes(bytes))
        .collect()
}

#[test]
fn a_new_frame_equals_the_reference() -> Result<()> {
    let clip = frames(3);
    let made = clip.clone().rife(&model("steps_between"), &twice())?;
    assert_eq!(made.info().frame_count, 6);
    assert_eq!(made.info().frame_rate, Some(Rational::new(48, 1)));
    assert!(
        largest_difference(&samples(&made, 1), &expected()) < 1e-5,
        "the frame between the first two"
    );
    for n in 0..3 {
        assert_eq!(samples(&made, 2 * n), samples(&clip, n), "old frame {n}");
    }
    // Nothing comes after the last one.
    assert_eq!(samples(&made, 5), samples(&clip, 2), "the last frame");
    let frame = revontulet_testkit::render_frame(&made, 3)?;
    assert_eq!(
        frame.properties().duration,
        Some(Rational::new(1, 48)),
        "how long a new frame is shown"
    );
    revontulet_testkit::check_gpu(&made, 2e-5);
    Ok(())
}

#[test]
fn different_scenes_are_not_mixed() -> Result<()> {
    let clip = frames(2);
    let model = model("steps_between");
    let limited = |limit| {
        clip.clone()
            .rife(&model, &settings(Rational::new(3, 1), limit))
    };
    // The two differ by a little more than a third.
    let made = limited(0.3)?;
    let held = |n| -> Vec<f32> {
        let samples = samples(&clip, n);
        samples
            .iter()
            .map(|sample| sample.clamp(0.0, 1.0))
            .collect()
    };
    assert_eq!(samples(&made, 1), held(0), "the one before is nearer");
    assert_eq!(samples(&made, 2), held(1), "the one after is nearer");
    revontulet_testkit::check_gpu(&made, 2e-5);
    let halfway = clip
        .clone()
        .rife(&model, &settings(Rational::new(2, 1), 0.3))?;
    assert_eq!(samples(&halfway, 1), held(0), "the earlier one halfway");

    let never = limited(1.0)?;
    let mixed = limited(0.6)?;
    assert_eq!(samples(&mixed, 1), samples(&never, 1), "one scene");
    assert!(
        largest_difference(&samples(&mixed, 1), &held(0)) > 0.1,
        "a new picture"
    );
    Ok(())
}

#[test]
fn frames_of_other_colours_are_not_mixed() -> Result<()> {
    let clip = frames(1);
    let mut properties = FrameProperties::default();
    properties.colour.primaries = ColourPrimaries::Bt2020;
    let other = info(PlaneLayout::Rgb, WIDTH, 1);
    let other = revontulet_testkit::painted_clip(other, properties, |_| 0.5);
    let both = Clip::from_filter(
        vec![clip.clone(), other],
        Joined(info(PlaneLayout::Rgb, WIDTH, 2)),
    );
    let made = both.rife(&model("steps_between"), &settings(Rational::new(3, 1), 1.0))?;
    assert_eq!(samples(&made, 1), samples(&clip, 0), "the nearer one");
    assert!(
        samples(&made, 2).iter().all(|&sample| sample == 0.5),
        "the nearer one"
    );
    let primaries = |n| -> Result<ColourPrimaries> {
        let frame = revontulet_testkit::render_frame(&made, n)?;
        Ok(frame.properties().colour.primaries)
    };
    assert_ne!(primaries(1)?, ColourPrimaries::Bt2020, "those of the first");
    assert_eq!(
        primaries(2)?,
        ColourPrimaries::Bt2020,
        "those of the second"
    );
    revontulet_testkit::check_gpu(&made, 2e-5);
    Ok(())
}

#[test]
fn plugins_can_feed_several_frames() -> Result<()> {
    let clip = frames(3);
    let inputs = NetworkInputs::new()
        .frames(&clip, |n| n)
        .frames(&clip, |n| n + 1)
        .number(|n| if n == 0 { 0.5 } else { 0.25 })
        .plane(NetworkPlane::Across)
        .plane(NetworkPlane::Down)
        .plane(NetworkPlane::StepAcross)
        .plane(NetworkPlane::StepDown);
    let made = model("steps_between").run(inputs, 3)?;
    assert!(
        largest_difference(&samples(&made, 0), &expected()) < 1e-5,
        "the same as with `rife`"
    );
    revontulet_testkit::check_gpu(&made, 2e-5);
    let quarter = settings(Rational::new(4, 1), 1.0);
    let other = clip.rife(&model("steps_between"), &quarter)?;
    assert_eq!(samples(&made, 1), samples(&other, 5), "at a quarter");
    Ok(())
}

#[test]
fn what_does_not_fit_is_told() {
    let (small, large) = (frames(2), clip(PlaneLayout::Rgb, WIDTH + 1, 2));
    let grey = clip(PlaneLayout::Grey, WIDTH, 2);
    let run = |name, inputs| model(name).run(inputs, 2);
    let rife = |clip: &Clip, name, settings: &RifeSettings| {
        let clip = clip.clone();
        clip.rife(&model(name), settings)
    };
    let mut many = NetworkInputs::new();
    for _ in 0..5 {
        many = many.frames(&small, |n| n);
    }
    let mut exactly = twice();
    exactly.rate = RifeRate::Exactly(Rational::new(60, 1));
    let mut without_rate = info(PlaneLayout::Rgb, WIDTH, 2);
    without_rate.frame_rate = None;
    let without_rate = revontulet_testkit::generated_clip(without_rate);
    let cases = [
        (run("steps_unet", NetworkInputs::new()), "there is no clip"),
        (
            run("steps_unet", NetworkInputs::new().number(|_| 0.5)),
            "there is no clip",
        ),
        (
            run("steps_between", NetworkInputs::new().frames(&small, |n| n)),
            "it takes 11 planes, and gets 3",
        ),
        (run("steps_between", many), "at most 14 can be"),
        (
            run(
                "steps_filled",
                NetworkInputs::new()
                    .frames(&small, |n| n)
                    .frames(&grey, |n| n),
            ),
            "",
        ),
        (
            run(
                "steps_filled",
                NetworkInputs::new()
                    .frames(&large, |n| n)
                    .frames(&grey, |n| n),
            ),
            "one clip is 36x21 and another 35x21",
        ),
        (
            run(
                "steps_filled",
                NetworkInputs::new()
                    .frames(&grey, |n| n)
                    .frames(&small, |n| n),
            ),
            "its result has 3 planes, and the clip has 1",
        ),
        (rife(&small, "steps_unet", &twice()), "it is not RIFE"),
        (rife(&grey, "steps_between", &twice()), "layout"),
        (
            rife(&small, "steps_between", &settings(Rational::new(0, 1), 1.0)),
            "more than 0",
        ),
        (
            rife(
                &small,
                "steps_between",
                &settings(Rational::new(101, 1), 1.0),
            ),
            "at most 100",
        ),
        (
            rife(
                &small,
                "steps_between",
                &settings(Rational::new(2, 1), f32::NAN),
            ),
            "invalid scene_change",
        ),
        (
            rife(&without_rate, "steps_between", &exactly),
            "no constant",
        ),
    ];
    for (made, expected) in cases {
        match (made, expected) {
            (Ok(_), "") => {}
            (Ok(_), expected) => panic!("it should fail with {expected}"),
            (Err(error), expected) => {
                let error = error.to_string();
                assert!(
                    !expected.is_empty() && error.contains(expected),
                    "{error}, and not {expected}"
                );
            }
        }
    }
    let made = rife(&small, "steps_between", &exactly).expect("24 become 60");
    assert_eq!(made.info().frame_count, 5);
}

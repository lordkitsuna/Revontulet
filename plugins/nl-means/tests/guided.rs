//! Bell curves as weights and a second clip as a guide, against results of vszip's `NLMeans`, which
//! are in `data` in steps of 8-bit video.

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
use revontulet_api::SampleFormat;
use revontulet_nl_means::NlMeansExt;
use revontulet_nl_means::NlMeansSettings;
use revontulet_nl_means::NlMeansWeighting;
use revontulet_testkit::Position;

const WIDTH: usize = 64;
const HEIGHT: usize = 48;

/// The original takes samples beyond the picture as black. No patch reaches there from this far.
const MARGIN: usize = 8;

/// Two pictures: a noisy one, and one with less noise that is also brighter.
const SOURCE: &[u8] = include_bytes!("data/nlg_src.u8");

const NOISY: usize = 0;
const GUIDE: usize = 1;

fn painted(picture: usize, properties: FrameProperties, change: fn(Position, f32) -> f32) -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let sample = SOURCE[(picture * HEIGHT + at.y) * WIDTH + at.x];
        change(at, f32::from(sample) / 255.0)
    })
}

fn clip(picture: usize) -> Clip {
    painted(picture, FrameProperties::default(), |_, sample| sample)
}

fn settings(strength: f32, patch: usize) -> NlMeansSettings {
    let mut settings = NlMeansSettings::default();
    (settings.strength, settings.chroma_strength) = (strength, strength);
    (settings.frames, settings.patch_radius) = (0, patch);
    settings.weights = NlMeansWeighting::Gaussian;
    settings
}

/// In steps of 8-bit video.
fn samples(clip: &Clip, n: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, n).expect("it renders");
    let rows = frame.rows::<f32>(0).expect("floats");
    rows.flatten().map(|sample| 255.0 * sample).collect()
}

fn check(made: &Clip, expected: &[u8]) {
    let (numbers, _) = expected.as_chunks::<4>();
    for (n, (found, expected)) in samples(made, 0).iter().zip(numbers).enumerate() {
        let (x, y) = (n % WIDTH, n / WIDTH);
        let is_inside = (MARGIN..WIDTH - MARGIN).contains(&x);
        if is_inside && (MARGIN..HEIGHT - MARGIN).contains(&y) {
            let expected = f32::from_le_bytes(*expected);
            assert!(
                (found - expected).abs() < 0.001,
                "{x}, {y}: {found}, {expected}"
            );
        }
    }
    revontulet_testkit::check_gpu(made, 0.00002);
}

/// The same settings with a guide.
fn with_guide(guide: Clip, settings: &NlMeansSettings) -> NlMeansSettings {
    let mut settings = settings.clone();
    settings.guide = Some(guide);
    settings
}

#[test]
fn bell_curves_match_the_original() {
    let made = clip(NOISY).nl_means(&settings(8.0, 4));
    check(&made.expect("valid"), include_bytes!("data/nlg_plain.f32"));
    let made = clip(NOISY).nl_means(&settings(16.0, 0));
    check(&made.expect("valid"), include_bytes!("data/nlg_single.f32"));
}

/// This is `wmode` 2 of the original.
#[test]
fn the_default_weights_match_the_original() {
    let mut settings = settings(12.0, 4);
    settings.weights = NlMeansWeighting::Compact;
    let made = clip(NOISY).nl_means(&settings).expect("valid");
    check(&made, include_bytes!("data/nlg_compact.f32"));
}

#[test]
fn a_guide_matches_the_original() {
    let made = clip(NOISY).nl_means(&with_guide(clip(GUIDE), &settings(8.0, 4)));
    check(&made.expect("valid"), include_bytes!("data/nlg_guided.f32"));
    let made = clip(NOISY).nl_means(&with_guide(clip(GUIDE), &settings(6.0, 0)));
    let expected = include_bytes!("data/nlg_single_guided.f32");
    check(&made.expect("valid"), expected);
}

/// With all frames around, both kinds of weights, and rounding.
#[test]
fn a_clip_as_its_own_guide_changes_nothing() {
    for (sample, layout) in [
        (SampleFormat::U8, PlaneLayout::Yuv420),
        (SampleFormat::U10, PlaneLayout::Rgb),
    ] {
        let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 3);
        let source = revontulet_testkit::painted_clip(
            info.expect("a valid clip"),
            FrameProperties::default(),
            |at| (100 + (at.x * 7 + at.y * 13 + at.frame * 5 + at.plane) % 23) as f32,
        );
        for weights in [NlMeansWeighting::Compact, NlMeansWeighting::Gaussian] {
            let mut settings = settings(6.0, 1);
            (settings.weights, settings.frames) = (weights, 1);
            let plain = source.clone().nl_means(&settings).expect("valid");
            let guided = source
                .clone()
                .nl_means(&with_guide(source.clone(), &settings));
            let guided = guided.expect("valid");
            let [plain, made] = [&plain, &guided]
                .map(|clip| revontulet_testkit::render_frame(clip, 1).expect("it renders"));
            let difference = revontulet_testkit::first_difference(&made, &plain);
            assert_eq!(difference, None, "{sample:?} {layout:?} {weights:?}");
            revontulet_testkit::check_gpu(&guided, 1.0);
        }
    }
}

/// Where no patch is alike, a sample stays as it is.
#[test]
fn nothing_alike_changes_nothing() {
    let made = clip(NOISY).nl_means(&settings(0.01, 1)).expect("valid");
    for (made, before) in samples(&made, 0).iter().zip(samples(&clip(NOISY), 0)) {
        assert!((made - before).abs() < 0.001, "{made}, {before}");
    }
    revontulet_testkit::check_gpu(&made, 0.00001);
}

/// All weights are tiny here, but not 0. A sample must not become a mean with the one that is
/// least unlike it.
#[test]
fn tiny_weights_change_nothing() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    // Any two samples that are compared are at least 10 steps apart.
    let steps = |at: Position| (at.x % 5 + at.y % 5 * 5) as f32 * 10.0;
    let paint = move |at| steps(at) / 255.0;
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let made = source.clone().nl_means(&settings(1.2, 0)).expect("valid");
    let before = samples(&source, 0);
    let inner = |n: &usize| (2..WIDTH - 2).contains(&(n % WIDTH));
    let inner = |n: &usize| inner(n) && (2..HEIGHT - 2).contains(&(n / WIDTH));
    let after = samples(&made, 0);
    for n in (0..WIDTH * HEIGHT).filter(inner) {
        let (made, before) = (after[n], before[n]);
        assert!((made - before).abs() < 0.001, "{n}: {made}, {before}");
    }
    revontulet_testkit::check_gpu(&made, 0.00001);
}

/// The guide says nothing about such samples, so their patches look like any other.
#[test]
fn what_is_no_number_does_not_spread() {
    let broken = |at: Position, sample| match (at.x, at.y) {
        (20, 20) => f32::NAN,
        (30, 20) => f32::INFINITY,
        (40, 20) => f32::NEG_INFINITY,
        _ => sample,
    };
    for weights in [NlMeansWeighting::Compact, NlMeansWeighting::Gaussian] {
        let mut settings = settings(30.0, 1);
        settings.weights = weights;
        let source = painted(NOISY, FrameProperties::default(), broken);
        let made = source
            .nl_means(&with_guide(clip(GUIDE), &settings))
            .expect("valid");
        let made_samples = samples(&made, 0);
        for (n, sample) in made_samples.iter().enumerate() {
            let is_broken = [20, 30, 40].map(|x| 20 * WIDTH + x).contains(&n);
            let is_normal = (0.0..=255.1).contains(sample);
            assert_eq!(is_normal, !is_broken, "{weights:?}, {n}: {sample}");
        }
        revontulet_testkit::check_gpu(&made, 0.0001);
    }
}

/// The first frame of one clip, and then the frames of another.
struct FirstThenOther {
    output: ClipInfo,
}

impl Filter for FirstThenOther {
    fn name(&self) -> &'static str {
        "test.first_then_other"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(n.min(1), n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        inputs.get(n.min(1), n).cloned()
    }
}

/// Frames of the guide that must not be mixed count like frames of the clip.
#[test]
fn frames_with_other_guides_are_left_out() {
    let shifted = |at: Position, sample: f32| sample + at.frame as f32 / 255.0;
    let source = painted(NOISY, FrameProperties::default(), shifted);
    let mut nearby = settings(8.0, 1);
    nearby.frames = 1;
    let result = |guide: Clip, settings: &NlMeansSettings| {
        let made = source.clone().nl_means(&with_guide(guide, settings));
        let made = made.expect("valid");
        revontulet_testkit::check_gpu(&made, 0.0001);
        samples(&made, 0)
    };
    let alone = result(clip(GUIDE), &settings(8.0, 1));
    let mut full = FrameProperties::default();
    full.colour.range = ColourRange::Full;
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::TopFirst;
    for properties in [full, interlaced] {
        let changing = FirstThenOther {
            output: clip(GUIDE).info().clone(),
        };
        let other = painted(GUIDE, properties.clone(), |_, sample| sample);
        let changing = Clip::from_filter(vec![clip(GUIDE), other], changing);
        let made = source.clone().nl_means(&with_guide(changing, &nearby));
        // Frames after the first are interlaced in one case, so only that one can be made.
        assert_eq!(samples(&made.expect("valid"), 0), alone, "{properties:?}");
    }
    assert_ne!(result(clip(GUIDE), &nearby), alone, "the same range");
}

#[test]
fn wrong_guides_are_refused() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT);
    let others = [
        (
            FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, WIDTH, HEIGHT),
            3,
        ),
        (
            FrameShape::new(SampleFormat::F32, PlaneLayout::Rgb, WIDTH, HEIGHT),
            3,
        ),
        (
            FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH + 1, HEIGHT),
            3,
        ),
        (
            FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, WIDTH, HEIGHT + 1),
            3,
        ),
        (shape, 2),
    ];
    for (shape, frames) in others {
        let info = ClipInfo::try_new(shape, frames).expect("a valid clip");
        let guide = revontulet_testkit::painted_clip(info, FrameProperties::default(), |_| 0.0);
        let error = clip(NOISY).nl_means(&with_guide(guide, &settings(8.0, 1)));
        let error = error.expect_err("another clip").to_string();
        assert!(error.contains("invalid guide"), "{error}");
    }
    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let guide = painted(GUIDE, properties, |_, sample| sample);
    let made = clip(NOISY)
        .nl_means(&with_guide(guide, &settings(8.0, 1)))
        .expect("valid settings");
    revontulet_testkit::check_gpu_refuses(&made, 0, "interlaced");
    let error = revontulet_testkit::render_frame(&made, 0).expect_err("two moments");
    assert!(error.to_string().contains("interlaced"), "{error}");
}

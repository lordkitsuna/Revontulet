//! The denoiser, seen from outside.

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
use revontulet_testkit::Position;

const WIDTH: usize = 48;
/// More rows than one band has.
const HEIGHT: usize = 80;

/// A dark and a bright half with a sharp edge, in 8-bit steps.
fn picture(at: Position, width: usize) -> f32 {
    if at.x < width / 2 { 60.0 } else { 180.0 }
}

/// Noise that differs from sample to sample, from -6 to 6.
fn noise(at: Position) -> f32 {
    let mut state = (at.frame * 7919 + at.plane * 104_729 + at.y * 1_299_709 + at.x) as u32;
    for shift in [15, 13] {
        state = (state ^ state >> shift).wrapping_mul(0x2c1b_3c6d);
    }
    ((state >> 16) % 13) as f32 - 6.0
}

fn noisy(sample: SampleFormat, layout: PlaneLayout, properties: FrameProperties) -> Clip {
    let unit = f32::from(sample.max_value().unwrap_or(1)) / 255.0;
    let info = ClipInfo::try_new(FrameShape::new(sample, layout, WIDTH, HEIGHT), 4);
    let info = info.expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let width = info_width(layout, at.plane);
        (picture(at, width) + noise(at)) * unit
    })
}

fn info_width(layout: PlaneLayout, plane: usize) -> usize {
    let size = FrameShape::new(SampleFormat::U8, layout, WIDTH, HEIGHT).plane_size(plane);
    size.expect("the plane exists").width
}

fn render(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

/// The mean squared distance to the picture without noise, in 8-bit steps.
fn error(frame: &Frame, plane: usize) -> f32 {
    let shape = frame.shape();
    let unit = f32::from(shape.sample.max_value().unwrap_or(1)) / 255.0;
    let rows: Vec<Vec<f32>> = match shape.sample {
        SampleFormat::U8 => read::<u8>(frame, plane),
        SampleFormat::F32 => read::<f32>(frame, plane),
        _ => read::<u16>(frame, plane),
    };
    let mut sum = 0.0;
    let mut count = 0.0;
    for (y, row) in rows.iter().enumerate() {
        for (x, sample) in row.iter().enumerate() {
            let at = Position {
                frame: 0,
                plane,
                x,
                y,
            };
            let difference = sample / unit - picture(at, row.len());
            sum += difference * difference;
            count += 1.0;
        }
    }
    sum / count
}

fn read<T: revontulet_api::Sample + Into<f32>>(frame: &Frame, plane: usize) -> Vec<Vec<f32>> {
    let rows = frame.rows::<T>(plane).expect("the plane has this type");
    rows.map(|row| row.iter().map(|sample| (*sample).into()).collect())
        .collect()
}

fn settings(strength: f32) -> NlMeansSettings {
    let mut settings = NlMeansSettings::default();
    settings.strength = strength;
    settings.chroma_strength = strength;
    settings
}

#[test]
fn noise_shrinks_and_edges_stay_in_every_format() {
    for sample in [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32] {
        for layout in [PlaneLayout::Yuv420, PlaneLayout::Rgb] {
            let mut properties = FrameProperties::default();
            properties.colour.range = ColourRange::Limited;
            let clip = noisy(sample, layout, properties.clone());
            let clean = clip
                .clone()
                .nl_means(&settings(12.0))
                .expect("valid settings");
            assert_eq!(clean.info(), clip.info());
            for n in [0, 2] {
                let (before, after) = (render(&clip, n), render(&clean, n));
                assert_eq!(after.properties(), &properties);
                for plane in 0..3 {
                    let (before, after) = (error(&before, plane), error(&after, plane));
                    assert!(
                        after < before / 8.0,
                        "{sample:?} {layout:?}, frame {n}, plane {plane}: {before} to {after}"
                    );
                }
            }
        }
    }
}

/// How much a sample may differ on the GPU: a rounding step.
fn tolerance(sample: SampleFormat) -> f32 {
    if sample == SampleFormat::F32 {
        1e-5
    } else {
        1.0
    }
}

#[test]
fn the_gpu_does_the_same() {
    for sample in [SampleFormat::U8, SampleFormat::U10, SampleFormat::F32] {
        for (layout, frames) in [(PlaneLayout::Yuv420, 1), (PlaneLayout::Rgb, 0)] {
            let clip = noisy(sample, layout, FrameProperties::default());
            let mut settings = settings(12.0);
            settings.frames = frames;
            let clean = clip.clone().nl_means(&settings).expect("valid settings");
            revontulet_testkit::check_gpu(&clean, tolerance(sample));
            settings.chroma_strength = 0.0;
            let clean = clip.nl_means(&settings).expect("valid settings");
            revontulet_testkit::check_gpu(&clean, tolerance(sample));
        }
    }
}

/// The filter works in bands and with sums. This does it the plain way.
#[test]
fn the_result_is_what_the_formula_says() {
    let clip = noisy(
        SampleFormat::F32,
        PlaneLayout::Grey,
        FrameProperties::default(),
    );
    let mut settings = settings(9.0);
    settings.patch_radius = 1;
    let clean = clip.clone().nl_means(&settings).expect("valid settings");
    let frames: Vec<Vec<Vec<f32>>> = (0..3).map(|n| read::<f32>(&render(&clip, n), 0)).collect();
    for n in [0, 1] {
        check_formula(&frames, n, &read::<f32>(&render(&clean, n), 0));
    }
}

/// `frames` are the first three of the clip, and `made` is the denoised frame `n`.
fn check_formula(frames: &[Vec<Vec<f32>>], n: usize, made: &[Vec<f32>]) {
    let sample = |frame: usize, x: i32, y: i32| {
        let clamp = |at: i32, size: usize| usize::try_from(at).map_or(0, |at| at.min(size - 1));
        frames[frame][clamp(y, HEIGHT)][clamp(x, WIDTH)]
    };
    for (x, y) in [(0, 0), (23, 40), (24, 63), (30, 64), (47, 79)] {
        let (mut total, mut weights, mut largest) = (0.0, 0.0, 0.0_f32);
        for frame in n.saturating_sub(1)..=n + 1 {
            for down in -2..=2 {
                for across in -2..=2 {
                    if (frame, down, across) == (n, 0, 0) {
                        continue;
                    }
                    let mut sum = 0.0;
                    for v in -1..=1 {
                        for u in -1..=1 {
                            let other = sample(frame, x + across + u, y + down + v);
                            sum += (sample(n, x + u, y + v) - other).powi(2);
                        }
                    }
                    let strength = 9.0 / 255.0;
                    let weight = (1.0 - sum / 9.0 / (strength * strength)).max(0.0).powi(2);
                    total += weight * sample(frame, x + across, y + down);
                    weights += weight;
                    largest = largest.max(weight);
                }
            }
        }
        let own = sample(n, x, y);
        let expected = match largest > 0.0 {
            true => (total + largest * own) / (weights + largest),
            false => own,
        };
        let found = made[usize::try_from(y).expect("a row")][usize::try_from(x).expect("a column")];
        assert!(
            (found - expected).abs() < 1e-5,
            "frame {n}, {x}, {y}: {found} is not {expected}"
        );
    }
}

#[test]
fn no_strength_changes_nothing() {
    let clip = noisy(
        SampleFormat::U8,
        PlaneLayout::Yuv420,
        FrameProperties::default(),
    );
    let same = clip
        .clone()
        .nl_means(&settings(0.0))
        .expect("valid settings");
    let difference = revontulet_testkit::first_difference(&render(&same, 1), &render(&clip, 1));
    assert_eq!(difference, None);
}

#[test]
fn wrong_settings_and_interlaced_frames_are_refused() {
    let clip = noisy(
        SampleFormat::U8,
        PlaneLayout::Grey,
        FrameProperties::default(),
    );
    for strength in [-1.0, f32::NAN, 256.0] {
        assert!(
            clip.clone().nl_means(&settings(strength)).is_err(),
            "{strength}"
        );
    }
    let mut too_wide = settings(1.0);
    too_wide.search_radius = 17;
    assert!(clip.nl_means(&too_wide).is_err(), "too many samples");

    let mut properties = FrameProperties::default();
    properties.field_order = FieldOrder::TopFirst;
    let clip = noisy(SampleFormat::U8, PlaneLayout::Grey, properties);
    let clean = clip.nl_means(&settings(1.0)).expect("valid settings");
    assert!(
        revontulet_testkit::render_frame(&clean, 0).is_err(),
        "an interlaced frame"
    );
}

#[test]
fn a_sample_that_is_no_number_does_not_spread() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 32, 32);
    let info = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let paint = |at: Position| match (at.frame, at.x, at.y) {
        (1, 16, 16) => f32::NAN,
        (1, 17, 16) => f32::INFINITY,
        _ => 0.5,
    };
    let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), paint);
    let clean = clip.nl_means(&settings(4.0)).expect("valid settings");
    revontulet_testkit::check_gpu(&clean, tolerance(SampleFormat::F32));
    for (n, expected) in [(0, 0), (1, 2), (2, 0)] {
        let rows = read::<f32>(&render(&clean, n), 0);
        let found = rows.iter().flatten().filter(|value| **value != 0.5).count();
        assert_eq!(found, expected, "frame {n}");
    }
}

/// Gives every frame but the first other properties.
struct Relabel {
    output: ClipInfo,
    properties: FrameProperties,
}

impl Filter for Relabel {
    fn name(&self) -> &'static str {
        "test.relabel"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let frame = inputs.get(0, n)?;
        Ok(match n {
            0 => frame.clone(),
            _ => frame.with_properties(self.properties.clone()),
        })
    }
}

/// Whether every frame of a clip can be denoised.
fn properties_allow(clip: &Clip) -> bool {
    render(clip, 1).properties().field_order != FieldOrder::TopFirst
}

/// A frame that must not be mixed in gives the same result as none at all.
#[test]
fn unlike_neighbours_are_left_out() {
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::TopFirst;
    let mut full = FrameProperties::default();
    full.colour.range = ColourRange::Full;
    let clip = noisy(
        SampleFormat::U8,
        PlaneLayout::Grey,
        FrameProperties::default(),
    );
    let mut alone = settings(12.0);
    alone.frames = 0;
    let denoise = |clip: &Clip, settings: &NlMeansSettings| {
        render(&clip.clone().nl_means(settings).expect("valid settings"), 0)
    };
    let expected = denoise(&clip, &alone);
    let mixed = denoise(&clip, &settings(12.0));
    let difference = revontulet_testkit::first_difference(&mixed, &expected);
    assert!(difference.is_some(), "a frame like the first is used");
    for properties in [interlaced, full] {
        let relabel = Relabel {
            output: clip.info().clone(),
            properties,
        };
        let changed = Clip::from_filter(vec![clip.clone()], relabel);
        let clean = changed.clone().nl_means(&settings(12.0));
        // Frames after the first are interlaced in one case.
        if properties_allow(&changed) {
            revontulet_testkit::check_gpu(
                &clean.expect("valid settings"),
                tolerance(SampleFormat::U8),
            );
        }
        let found = denoise(&changed, &settings(12.0));
        let difference = revontulet_testkit::first_difference(&found, &expected);
        assert_eq!(difference, None);
    }
}

//! Milestone 1: the example filter works on every kind of sample, and filters
//! that break the contract get a clear error.

#![forbid(unsafe_code)]

use std::error::Error as _;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_testkit::generated_clip;
use revontulet_testkit::render_frame;

/// Averages each frame with the one before it: the example of the plugin
/// guide, for every sample type.
struct BlendPrevious {
    output: ClipInfo,
}

impl Filter for BlendPrevious {
    fn name(&self) -> &'static str {
        "blend.previous"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame_clamped(0, n, -1);
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let previous = inputs.get_clamped(0, n, -1)?;
        let current = inputs.get(0, n)?;
        let mut output = context.new_frame_like(current);
        match self.output.sample {
            SampleFormat::U8 => blend(&mut output, previous, current, u8::midpoint)?,
            SampleFormat::F32 => blend(&mut output, previous, current, f32::midpoint)?,
            _ => blend(&mut output, previous, current, u16::midpoint)?,
        }
        Ok(output.finish())
    }
}

fn blend<T: Sample>(
    output: &mut FrameMut,
    previous: &Frame,
    current: &Frame,
    midpoint: fn(T, T) -> T,
) -> Result<()> {
    for plane in 0..output.shape().layout.plane_count() {
        let sources = previous.rows::<T>(plane)?.zip(current.rows::<T>(plane)?);
        for (row, (a, b)) in output.rows_mut::<T>(plane)?.zip(sources) {
            for ((out, a), b) in row.iter_mut().zip(a).zip(b) {
                *out = midpoint(*a, *b);
            }
        }
    }
    Ok(())
}

/// What a filter does wrong, or unusually.
#[derive(Clone, Copy)]
enum Behaviour {
    RequestPastTheEnd,
    RequestMissingInput,
    ReadUnrequested,
    PanicInRequest,
    PanicInRequestMore,
    PanicInRender,
    ReturnInputOfOtherSize,
    FailWithOwnError,
    /// Not wrong: asks for frame 3 only after seeing frame `n`.
    RequestMore,
}

struct Probe {
    output: ClipInfo,
    behaviour: Behaviour,
}

impl Filter for Probe {
    fn name(&self) -> &'static str {
        "test.probe"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        match self.behaviour {
            Behaviour::RequestPastTheEnd => requests.frame(0, FRAMES),
            Behaviour::RequestMissingInput => requests.frame_clamped(1, n, 0),
            Behaviour::PanicInRequest => panic!("broken in request, frame {n}"),
            _ => requests.frame(0, n),
        }
    }

    fn request_more(&self, n: usize, ready: &Inputs, requests: &mut Requests) -> Result<()> {
        match self.behaviour {
            Behaviour::PanicInRequestMore => panic!("broken in request_more"),
            Behaviour::RequestMore => {
                ready.get(0, n)?;
                requests.frame(0, n);
                requests.frame(0, 3);
            }
            _ => {}
        }
        Ok(())
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        match self.behaviour {
            Behaviour::ReadUnrequested => inputs.get(0, n + 1).cloned(),
            Behaviour::PanicInRender => panic!("broken in render"),
            Behaviour::RequestMore => inputs.get(0, 3).cloned(),
            Behaviour::FailWithOwnError => {
                Err(Error::from_plugin(std::io::Error::other("no model file")))
            }
            Behaviour::ReturnInputOfOtherSize => inputs.get(0, n).cloned(),
            _ => Ok(context.new_frame().finish()),
        }
    }
}

const FRAMES: usize = 5;

fn info(sample: SampleFormat) -> ClipInfo {
    let shape = FrameShape::new(sample, PlaneLayout::Yuv420, 7, 5);
    ClipInfo::try_new(shape, FRAMES).expect("7x5 with 5 frames is valid")
}

fn samples<T: Sample>(frame: &Frame, plane: usize) -> Vec<T> {
    let rows = frame.rows::<T>(plane).expect("the plane holds this type");
    rows.flatten().copied().collect()
}

fn check_blend<T: Sample + PartialEq + std::fmt::Debug>(
    sample: SampleFormat,
    midpoint: fn(T, T) -> T,
) {
    let source = generated_clip(info(sample));
    let filter = BlendPrevious {
        output: source.info().clone(),
    };
    let blended = Clip::from_filter(vec![source.clone()], filter);
    for n in 0..FRAMES {
        let previous = render_frame(&source, n.saturating_sub(1)).expect("the source renders");
        let current = render_frame(&source, n).expect("the source renders");
        let output = render_frame(&blended, n).expect("the blend renders");
        assert_eq!(output.shape(), current.shape(), "frame {n}");
        assert_eq!(output.properties(), current.properties(), "frame {n}");
        assert!(
            output.properties().timestamp.is_some(),
            "the source must set properties for this test to mean anything"
        );
        for plane in 0..3 {
            let a: Vec<T> = samples(&previous, plane);
            let b: Vec<T> = samples(&current, plane);
            let expected: Vec<T> = a.iter().zip(&b).map(|(a, b)| midpoint(*a, *b)).collect();
            assert_eq!(
                samples::<T>(&output, plane),
                expected,
                "{sample:?}, frame {n}, plane {plane}"
            );
            assert_ne!(expected, vec![expected[0]; expected.len()], "flat plane");
        }
    }
}

#[test]
fn the_example_filter_blends_8_bit_frames() {
    check_blend::<u8>(SampleFormat::U8, u8::midpoint);
}

#[test]
fn the_example_filter_blends_10_bit_frames() {
    check_blend::<u16>(SampleFormat::U10, u16::midpoint);
}

#[test]
fn the_example_filter_blends_float_frames() {
    check_blend::<f32>(SampleFormat::F32, f32::midpoint);
}

/// Renders frame 1 of a probe.
fn probe(behaviour: Behaviour) -> Result<Frame> {
    let output = info(SampleFormat::U8);
    let mut wide = output.clone();
    wide.width *= 2;
    let input = match behaviour {
        Behaviour::ReturnInputOfOtherSize => generated_clip(wide),
        _ => generated_clip(output.clone()),
    };
    render_frame(
        &Clip::from_filter(vec![input], Probe { output, behaviour }),
        1,
    )
}

/// The inner error, after checking that the engine named the filter and frame.
fn probe_error(behaviour: Behaviour) -> Error {
    match probe(behaviour) {
        Err(Error::InFilter {
            filter: "test.probe",
            frame: 1,
            source,
        }) => Error::clone(&source),
        other => panic!("expected an error in test.probe, frame 1, got {other:?}"),
    }
}

#[test]
fn a_request_past_the_end_is_an_error() {
    let error = probe_error(Behaviour::RequestPastTheEnd);
    assert!(
        matches!(
            error,
            Error::OutOfRange {
                input: 0,
                frame: FRAMES,
                frame_count: FRAMES
            }
        ),
        "{error:?}"
    );
}

#[test]
fn a_request_to_a_missing_input_is_an_error() {
    let error = probe_error(Behaviour::RequestMissingInput);
    assert!(
        matches!(
            error,
            Error::NoSuchInput {
                input: 1,
                input_count: 1
            }
        ),
        "{error:?}"
    );
}

#[test]
fn reading_an_unrequested_frame_is_an_error() {
    let error = probe_error(Behaviour::ReadUnrequested);
    assert!(
        matches!(error, Error::NotRequested { input: 0, frame: 2 }),
        "{error:?}"
    );
}

#[test]
fn panics_become_errors() {
    for (behaviour, expected) in [
        (Behaviour::PanicInRequest, "broken in request, frame 1"),
        (Behaviour::PanicInRequestMore, "broken in request_more"),
        (Behaviour::PanicInRender, "broken in render"),
    ] {
        match probe_error(behaviour) {
            Error::Panicked { message } => assert_eq!(message, expected),
            other => panic!("expected a caught panic, got {other:?}"),
        }
    }
}

#[test]
fn a_frame_of_the_wrong_size_is_an_error() {
    let error = probe_error(Behaviour::ReturnInputOfOtherSize);
    assert!(matches!(error, Error::WrongOutput { .. }), "{error:?}");
}

#[test]
fn a_plugins_own_error_can_be_recovered() {
    match probe_error(Behaviour::FailWithOwnError) {
        Error::Plugin(error) => {
            assert!(error.is::<std::io::Error>(), "{error:?}");
        }
        other => panic!("expected the plugin's error, got {other:?}"),
    }
}

#[test]
fn messages_name_the_filter_and_do_not_repeat_themselves() {
    let error = probe(Behaviour::FailWithOwnError).expect_err("the probe fails");
    assert_eq!(error.to_string(), "test.probe, frame 1: no model file");
    assert!(error.source().is_none(), "the message already says it all");
}

#[test]
fn request_more_adds_frames() {
    let output = probe(Behaviour::RequestMore).expect("the probe renders");
    let source = generated_clip(info(SampleFormat::U8));
    let expected = render_frame(&source, 3).expect("the source renders");
    assert_eq!(samples::<u8>(&output, 0), samples::<u8>(&expected, 0));
}

#[test]
fn an_impossible_clip_fails_before_rendering() {
    let mut output = info(SampleFormat::U8);
    output.width = 0;
    let broken = Clip::from_filter(
        Vec::new(),
        Probe {
            output,
            behaviour: Behaviour::PanicInRequest,
        },
    );
    let clip = Clip::from_filter(
        vec![broken],
        BlendPrevious {
            output: info(SampleFormat::U8),
        },
    );
    let error = render_frame(&clip, 0).expect_err("the graph is invalid");
    assert!(
        matches!(
            error,
            Error::InvalidArgument {
                filter: "test.probe",
                ..
            }
        ),
        "{error:?}"
    );
}

//! Comparing a filter's two ways of working.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::GpuUse;
use revontulet_api::RenderSettings;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_engine::Output;

use crate::reference::Reference;

/// Makes every frame of `clip` on the GPU and on the CPU, and checks that no
/// sample differs by more than `tolerance`, in numbers of the sample format.
/// Properties have to be equal.
///
/// Without a GPU it does nothing but say so, unless the environment variable
/// `REVONTULET_REQUIRE_GPU` is set.
///
/// # Panics
/// If the frames differ, or one cannot be made.
pub fn check_gpu(clip: &Clip, tolerance: f32) {
    let Some(output) = start(clip, (0..clip.info().frame_count).collect()) else {
        return;
    };
    assert!(
        output.gpu_memory().is_some(),
        "no filter of the clip works on the GPU"
    );
    let mut reference = Reference::try_new(clip).expect("the graph is valid");
    let mut count = 0;
    for (n, found) in output.enumerate() {
        let found = found.expect("the GPU makes the frame");
        let expected = reference.frame(n).expect("the CPU makes the frame");
        assert_eq!(found.shape(), expected.shape(), "frame {n}");
        assert_eq!(found.properties(), expected.properties(), "frame {n}");
        for plane in 0..found.shape().layout.plane_count() {
            // Each plane is stored as exactly one of these types.
            let checked = check_plane::<u8>(&found, &expected, plane, tolerance)
                .or_else(|_| check_plane::<u16>(&found, &expected, plane, tolerance))
                .or_else(|_| check_plane::<f32>(&found, &expected, plane, tolerance));
            if let Some(reason) = checked.expect("the plane has one of the types") {
                panic!("frame {n}, plane {plane}, {reason}");
            }
        }
        count += 1;
    }
    assert_eq!(count, clip.info().frame_count, "every frame was compared");
}

/// Checks that the GPU's way of making frame `n` of `clip` ends in an error whose text has
/// `part` in it.
///
/// Without a GPU it does what [`check_gpu`] does.
///
/// # Panics
/// If the frame can be made, or the error is another one.
pub fn check_gpu_refuses(clip: &Clip, n: usize, part: &str) {
    let Some(mut output) = start(clip, vec![n]) else {
        return;
    };
    let made = output.next().expect("a frame was asked for");
    let error = made.expect_err("the GPU refuses the frame").to_string();
    assert!(error.contains(part), "{error}");
}

/// Starts to make these frames on the GPU. `None` if there is none.
fn start(clip: &Clip, order: Vec<usize>) -> Option<Output> {
    let mut settings = RenderSettings::default();
    settings.gpu = GpuUse::Required;
    match Output::start(clip, order, &settings) {
        Err(Error::Gpu { reason, .. }) => {
            assert!(
                std::env::var_os("REVONTULET_REQUIRE_GPU").is_none(),
                "REVONTULET_REQUIRE_GPU is set, but: {reason}"
            );
            eprintln!("skipped: {reason}");
            None
        }
        started => Some(started.expect("the graph is valid")),
    }
}

/// Describes the first sample that differs too much.
fn check_plane<T: Sample + Into<f32>>(
    found: &Frame,
    expected: &Frame,
    plane: usize,
    tolerance: f32,
) -> Result<Option<String>> {
    let rows = found.rows::<T>(plane)?.zip(expected.rows::<T>(plane)?);
    for (y, (found, expected)) in rows.enumerate() {
        for (x, (&found, &expected)) in found.iter().zip(expected).enumerate() {
            let (found, expected): (f32, f32) = (found.into(), expected.into());
            let is_same = found == expected || (found.is_nan() && expected.is_nan());
            // False for a difference that is no number.
            let is_close = (found - expected).abs() <= tolerance;
            if !is_same && !is_close {
                return Ok(Some(format!(
                    "row {y}, column {x}: {found} on the GPU, {expected} on the CPU"
                )));
            }
        }
    }
    Ok(None)
}

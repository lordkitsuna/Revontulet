//! Videos that are compared with their originals. These need FFmpeg.

use std::fs;
use std::num::NonZeroUsize;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::process::Command;

use revontulet_workflow::Comparison;
use revontulet_workflow::Files;
use revontulet_workflow::Workflow;

/// A folder of its own for each test, which goes with it.
struct Folder(PathBuf);

impl Folder {
    fn new(test: &str) -> Self {
        let name = format!("revontulet-compare-{test}-{}", process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a temporary folder");
        Self(folder)
    }

    /// Makes a file without loss out of a test clip.
    fn made(&self, clip: &str, name: &str, filter: &str) -> PathBuf {
        let clip = testdata(clip);
        self.encoded(&["-i", clip.to_str().expect("it is text")], name, filter)
    }

    fn encoded(&self, input: &[&str], name: &str, filter: &str) -> PathBuf {
        let file = self.0.join(name);
        let status = Command::new("ffmpeg")
            .args(["-v", "error"])
            .args(input)
            .args(["-frames:v", "12", "-vf", filter, "-an", "-c:v", "ffv1"])
            .arg(&file)
            .status()
            .expect("FFmpeg runs");
        assert!(status.success(), "FFmpeg makes {name}");
        file
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // A folder left behind in the temporary folder does no harm.
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn testdata(clip: &str) -> PathBuf {
    let clips = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/video");
    clips.join(clip)
}

fn compare(new: &Path, original: &Path, every: usize) -> Result<Comparison, String> {
    let every = NonZeroUsize::new(every).expect("not 0");
    revontulet_workflow::compare(new, original, &Files::all(), every, |_| {
        ControlFlow::Continue(())
    })
}

fn means(comparison: &Comparison) -> Vec<(&str, f64)> {
    let scores = comparison.scores.iter();
    scores.map(|score| (score.name, score.mean)).collect()
}

const SAME: [(&str, f64); 5] = [
    ("SSIMULACRA2", 100.0),
    ("Butteraugli", 0.0),
    ("XPSNR Y", f64::INFINITY),
    ("XPSNR U", f64::INFINITY),
    ("XPSNR V", f64::INFINITY),
];

#[test]
fn more_bits_alone_change_nothing() {
    let folder = Folder::new("bits");
    let plain = folder.made("h264_bframes.mkv", "plain.mkv", "format=yuv420p");
    let deeper = folder.made("h264_bframes.mkv", "deeper.mkv", "format=yuv420p10le");
    for (new, original) in [(&plain, &plain), (&deeper, &plain), (&plain, &deeper)] {
        let found = compare(new, original, 1).expect("they fit together");
        let found = means(&found);
        for ((name, mean), (expected_name, expected)) in found.iter().zip(SAME) {
            assert_eq!(*name, expected_name, "{new:?}, {original:?}");
            let is_near = *mean == expected || (mean - expected).abs() < 0.001;
            assert!(is_near, "{name} of {new:?} and {original:?}: {mean}");
        }
        assert_eq!(found.len(), SAME.len(), "{new:?}, {original:?}");
    }
}

/// The same errors in all planes give the same XPSNR, as the weights are those of the brightness.
#[test]
fn the_worst_frame_and_each_plane_are_found() {
    let folder = Folder::new("worst");
    let plain = folder.made("h264_bframes.mkv", "plain.mkv", "format=yuv444p");
    let wrong = "format=yuv444p,lutyuv=y=val+5:u=val+5:v=val+5:enable='eq(n,6)'";
    let wrong = folder.made("h264_bframes.mkv", "wrong.mkv", wrong);
    let found = compare(&wrong, &plain, 1).expect("they fit together");
    assert_eq!(found.scores.len(), 5, "{found:?}");
    for score in &found.scores {
        assert_eq!(score.worst_frame, 6, "{score:?}");
        assert!(score.worst.is_finite(), "{score:?}");
    }
    let [.., y, u, v] = found.scores.as_slice() else {
        panic!("there are five");
    };
    for plane in [u, v] {
        // A few samples are so bright that they cannot have all of the error.
        assert!((plane.worst - y.worst).abs() < 0.01, "{plane:?}, {y:?}");
    }
    // One of twelve frames has errors, and they add up as amplitudes.
    let expected = y.worst + 20.0 * 12.0_f64.log10();
    assert!((y.mean - expected).abs() < 0.0005, "{y:?}");

    let third = compare(&wrong, &plain, 3).expect("they fit together");
    assert_eq!(third.scores[0].worst_frame, 6, "the number in the video");
    let fourth = compare(&wrong, &plain, 4).expect("they fit together");
    assert_eq!(
        fourth.scores[0].mean, 100.0,
        "the wrong frame is not looked at"
    );
}

#[test]
fn hdr_has_only_the_measure_that_suits_it() {
    let folder = Folder::new("hdr");
    let filter = "format=yuv420p10le,\
                  setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc";
    let clip = folder.made("h264_bframes.mkv", "hdr.mkv", filter);
    let found = compare(&clip, &clip, 1).expect("they fit together");
    let names: Vec<&str> = means(&found).iter().map(|(name, _)| *name).collect();
    assert_eq!(names, ["XPSNR Y", "XPSNR U", "XPSNR V"], "{found:?}");
    assert_eq!(found.left_out.len(), 1, "{found:?}");
}

#[test]
fn what_does_not_fit_together_is_refused() {
    let folder = Folder::new("refused");
    let clip = "h264_bframes.mkv";
    let plain = folder.made(clip, "plain.mkv", "null");
    let small = folder.made(clip, "small.mkv", "scale=64:48");
    let short = folder.made(clip, "short.mkv", "trim=end_frame=9");
    for (new, expected) in [(small, "it is 64x48"), (short, "it has 9 frames")] {
        let reason = compare(&new, &plain, 1).expect_err("they differ");
        assert!(reason.starts_with(expected), "{reason}");
    }
    let one = NonZeroUsize::MIN;
    let stopped = revontulet_workflow::compare(&plain, &plain, &Files::all(), one, |progress| {
        if progress.done == 2 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    });
    assert_eq!(stopped.expect_err("it was told to"), "it was stopped");
}

#[test]
fn what_files_do_not_say_about_colours_is_taken_for_the_usual() {
    let folder = Folder::new("unsaid");
    // Made from nothing, it does not say where its colour samples sit either.
    let input = ["-f", "lavfi", "-i", "testsrc2=size=96x64"];
    let clip = folder.encoded(&input, "unsaid.mkv", "format=yuv420p");
    let found = compare(&clip, &clip, 1).expect("they fit together");
    assert_eq!(found.scores.len(), 5, "{found:?}");
    let workflow: Workflow = "open unsaid.mkv".parse().expect("a valid workflow");
    let shown = revontulet_workflow::preview(&workflow, &folder.0, &Files::all(), 1, 0);
    shown.expect("it can be shown");
}

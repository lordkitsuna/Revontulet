//! What the test files share.

use std::io::Write;
use std::process::Command;
use std::process::Stdio;
use std::thread;

use revontulet_api::Clip;
use revontulet_api::Frame;
use revontulet_api::SampleFormat;

pub fn rendered(clip: &Clip, n: usize) -> Frame {
    revontulet_testkit::render_frame(clip, n).expect("the frame renders")
}

/// All samples of all frames, as FFmpeg stores raw video.
pub fn raw(clip: &Clip) -> Vec<u8> {
    let mut bytes = Vec::new();
    for n in 0..clip.info().frame_count {
        let frame = rendered(clip, n);
        for plane in 0..clip.info().plane_count() {
            if clip.info().sample == SampleFormat::U8 {
                for row in frame.rows::<u8>(plane).expect("bytes") {
                    bytes.extend_from_slice(row);
                }
            } else {
                for row in frame.rows::<u16>(plane).expect("two bytes") {
                    bytes.extend(row.iter().flat_map(|sample| sample.to_le_bytes()));
                }
            }
        }
    }
    bytes
}

/// What FFmpeg makes of raw video.
pub fn filtered(
    input: Vec<u8>,
    (width, height): (usize, usize),
    pixels: &str,
    filter: &str,
) -> Vec<u8> {
    let size = format!("{width}x{height}");
    let mut child = Command::new("ffmpeg")
        .args([
            "-v", "error", "-f", "rawvideo", "-pix_fmt", pixels, "-s", &size,
        ])
        .args([
            "-r",
            "25",
            "-i",
            "-",
            "-vf",
            filter,
            "-fps_mode",
            "passthrough",
        ])
        .args(["-f", "rawvideo", "-pix_fmt", pixels, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the tests need ffmpeg");
    let mut to = child.stdin.take().expect("it is a pipe");
    let writer = thread::spawn(move || to.write_all(&input));
    let output = child.wait_with_output().expect("ffmpeg runs");
    writer
        .join()
        .expect("no panic")
        .expect("ffmpeg reads it all");
    assert!(output.status.success(), "ffmpeg failed on {filter}");
    output.stdout
}

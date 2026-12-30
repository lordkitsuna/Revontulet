//! FFmpeg's filters, to compare with.

use std::io::Write;
use std::process::Command;
use std::process::Stdio;
use std::thread;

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

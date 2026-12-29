//! Writes two seconds of generated 1080p video to standard output:
//! `cargo run --release -p revontulet --example generated -- 10 | ffplay -`
//! The argument is the number of bits per sample, 8 or 10.

#![forbid(unsafe_code)]

use revontulet::ClipInfo;
use revontulet::Error;
use revontulet::FrameShape;
use revontulet::PlaneLayout;
use revontulet::Rational;
use revontulet::Result;
use revontulet::SampleFormat;
use revontulet::WriteY4mExt;

fn main() -> Result<()> {
    let sample = match std::env::args().nth(1).as_deref() {
        None | Some("8") => SampleFormat::U8,
        Some("10") => SampleFormat::U10,
        Some(other) => {
            return Err(Error::InvalidArgument {
                filter: "generated",
                argument: "bits per sample",
                reason: format!("it is {other}, but must be 8 or 10"),
            });
        }
    };
    let shape = FrameShape::new(sample, PlaneLayout::Yuv420, 1920, 1080);
    let mut info = ClipInfo::try_new(shape, 50)?;
    info.frame_rate = Some(Rational::new(25, 1));
    revontulet_testkit::generated_clip(info).write_y4m(std::io::stdout())
}

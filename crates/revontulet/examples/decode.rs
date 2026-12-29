//! Decodes a video file and writes it to standard output as Y4M:
//! `cargo run --release -p revontulet --example decode -- video.mkv | ffplay -`

#![forbid(unsafe_code)]

use revontulet::Error;
use revontulet::Result;
use revontulet::WriteY4mExt;
use revontulet::source;

fn main() -> Result<()> {
    let file = std::env::args_os()
        .nth(1)
        .ok_or_else(|| Error::InvalidArgument {
            filter: "decode",
            argument: "file",
            reason: "it is missing".to_owned(),
        })?;
    source::open(file)?.write_y4m(std::io::stdout())
}

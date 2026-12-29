//! The main benchmark: decodes a clip, averages each frame with the one before
//! and writes Y4M. Prints the milliseconds per frame.
//!
//! ```text
//! scripts/gen-benchmark-clip.sh target/benchmark.mkv
//! cargo run --release -p revontulet --example benchmark -- target/benchmark.mkv vulkan > /dev/null
//! ```
//!
//! The second argument is the decoder: `vulkan`, `cpu`, `ffmpeg` or `auto`.

#![forbid(unsafe_code)]

use std::time::Instant;

use revontulet::Error;
use revontulet::Result;
use revontulet::WriteY4mExt;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::IndexCache;
use revontulet::source::SourceSettings;
use revontulet_testkit::blend_previous;

fn main() -> Result<()> {
    let mut arguments = std::env::args_os().skip(1);
    let file = arguments
        .next()
        .ok_or_else(|| invalid("file", "it is missing"))?;
    let mut settings = SourceSettings::default();
    settings.index_cache = IndexCache::Off;
    settings.decoder = match arguments.next().as_ref().and_then(|name| name.to_str()) {
        Some("vulkan") => Decoder::Vulkan,
        Some("cpu") => Decoder::Cpu,
        Some("ffmpeg") => Decoder::Ffmpeg,
        Some("auto") | None => Decoder::Auto,
        Some(_) => {
            return Err(invalid("decoder", "it is not vulkan, cpu, ffmpeg or auto"));
        }
    };

    let start = Instant::now();
    let clip = source::open_with(file, &settings)?;
    let opened = start.elapsed();
    let frame_count = clip.info().frame_count;
    let start = Instant::now();
    blend_previous(clip).write_y4m(std::io::stdout())?;
    let rendered = start.elapsed();
    eprintln!(
        "opened in {:.0} ms, {frame_count} frames in {:.3} ms each",
        opened.as_secs_f64() * 1000.0,
        rendered.as_secs_f64() * 1000.0 / frame_count as f64
    );
    Ok(())
}

fn invalid(argument: &'static str, reason: &str) -> Error {
    Error::InvalidArgument {
        filter: "benchmark",
        argument,
        reason: reason.to_owned(),
    }
}

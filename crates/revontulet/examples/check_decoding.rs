//! Decodes the test clips on the GPU and on the CPU, and prints a report to send
//! in, from the folder of this repository:
//! `cargo run --release -p revontulet --example check_decoding`
//!
//! It names the GPU and its driver, but no files of yours.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitCode;

use revontulet::RenderSettings;
use revontulet::source;
use revontulet::source::Decoder;
use revontulet::source::FilmGrain;
use revontulet::source::IndexCache;
use revontulet::source::Messages;
use revontulet::source::SourceSettings;
use revontulet_engine::Output;
use revontulet_testkit::checksum;
use revontulet_vulkan::VideoDevice;

/// What became of a clip.
enum Outcome {
    Exact,
    /// With the number of frames that differ.
    Wrong(usize),
    /// The decoder does not take it. That is right for many of the clips.
    NotDecoded(String),
    Failed(String),
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    println!("Revontulet {} decoding report", env!("CARGO_PKG_VERSION"));
    let mut decoders = vec![("GPU", Decoder::Vulkan), ("CPU", Decoder::Cpu)];
    let device = VideoDevice::shared().and_then(|device| {
        device.check_decodes_video()?;
        Ok(device)
    });
    match device {
        Ok(device) => println!("GPU: {} ({})", device.name(), device.driver()),
        Err(error) => {
            println!("no usable GPU: {error}");
            decoders.remove(0);
        }
    }
    let mut clips = Vec::new();
    for entry in fs::read_dir("testdata/video")? {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "crc") {
            clips.push(path);
        }
    }
    clips.sort();
    let mut has_fault = false;
    let pairs = clips
        .iter()
        .flat_map(|clip| decoders.iter().map(move |decoder| (clip, decoder)));
    for (clip, (device, decoder)) in pairs {
        let text = match check(clip, decoder.clone())? {
            Outcome::Exact => "exact".to_owned(),
            Outcome::NotDecoded(reason) => format!("not decoded: {reason}"),
            Outcome::Wrong(count) => {
                has_fault = true;
                format!("WRONG: {count} frames differ")
            }
            Outcome::Failed(reason) => {
                has_fault = true;
                format!("FAILED: {reason}")
            }
        };
        let name = clip.file_name().unwrap_or_default();
        println!("{:<30} {device} {text}", name.display().to_string());
    }
    println!(
        "{}",
        if has_fault {
            "There are faults."
        } else {
            "No faults."
        }
    );
    Ok(if has_fault {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn check(file: &Path, decoder: Decoder) -> Result<Outcome, Box<dyn Error>> {
    // Few decoders add film grain, so its clips are compared without.
    let mut without_grain = file.as_os_str().to_owned();
    without_grain.push(".nograin.crc");
    let mut checksums = PathBuf::from(without_grain);
    if !checksums.exists() {
        let mut with_suffix = file.as_os_str().to_owned();
        with_suffix.push(".crc");
        checksums = PathBuf::from(with_suffix);
    }
    let mut expected = Vec::new();
    for line in fs::read_to_string(checksums)?.lines() {
        expected.push(u32::from_str_radix(line, 16)?);
    }

    let mut settings = SourceSettings::default();
    settings.decoder = decoder;
    settings.film_grain = FilmGrain::Remove;
    settings.index_cache = IndexCache::Off;
    settings.messages = Messages::Off;
    let clip = match source::open_with(file, &settings) {
        Ok(clip) => clip,
        Err(revontulet::Error::Open { reason, .. }) => return Ok(Outcome::NotDecoded(reason)),
        Err(error) => return Ok(Outcome::Failed(error.to_string())),
    };
    let order = (0..clip.info().frame_count).collect::<Vec<_>>();
    let mut wrong = expected.len().abs_diff(order.len());
    let frames = Output::start(&clip, order, &RenderSettings::default())?;
    for (frame, expected) in frames.zip(expected) {
        match frame {
            Ok(frame) => wrong += usize::from(checksum(&frame)? != expected),
            Err(error) => return Ok(Outcome::Failed(error.to_string())),
        }
    }
    Ok(match wrong {
        0 => Outcome::Exact,
        count => Outcome::Wrong(count),
    })
}

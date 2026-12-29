//! Raw frames from a running FFmpeg.

use std::io::Read;
use std::process::Command;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::RecvTimeoutError;
use std::thread;

use super::description::Description;
use super::indexer;
use super::process;
use super::process::Process;
use super::process::ProcessError;

/// How many frames may wait to be used.
const READ_AHEAD: usize = 2;

/// One decoded frame as FFmpeg wrote it.
#[derive(Debug)]
pub(crate) struct RawFrame {
    /// In units of the track's time base.
    pub(crate) time: Option<i64>,
    pub(crate) samples: Vec<u8>,
}

/// Raw frames from a running FFmpeg, in order. Dropping it ends the program.
#[derive(Debug)]
pub(crate) struct FrameStream {
    // Dropped first, so that the thread sending into it ends.
    frames: Receiver<Result<RawFrame, String>>,
    process: Process,
}

impl FrameStream {
    pub(crate) fn start(
        command: &mut Command,
        description: &Description,
        frame_bytes: usize,
    ) -> Result<Self, ProcessError> {
        // Not limited here: FFmpeg itself stops after a few frames when nobody
        // reads its output, and waiting here could block it forever.
        let (mark_sender, marks) = mpsc::channel();
        let description = description.clone();
        let (process, mut stdout) = Process::start(command, move |line| {
            match indexer::parse_mark(line, &description) {
                // The frame's time was announced, but its samples never come.
                Ok(None) if line.contains("non monoton") => {
                    let error = "FFmpeg left out a frame because of its time";
                    mark_sender.send(Err(error.to_owned())).ok()
                }
                Ok(None) => return true,
                // Sending fails if the stream was dropped; the program ends then.
                Ok(Some(mark)) => mark_sender.send(Ok(mark)).ok(),
                Err(error) => mark_sender.send(Err(error)).ok(),
            };
            false
        })?;
        let (sender, frames) = mpsc::sync_channel(READ_AHEAD);
        let reader = thread::Builder::new().spawn(move || {
            for mark in marks {
                let frame = mark.and_then(|mark| {
                    if mark.bytes != frame_bytes {
                        return Err(format!(
                            "the picture size changes: {} bytes instead of {frame_bytes}",
                            mark.bytes
                        ));
                    }
                    let mut samples = vec![0; frame_bytes];
                    stdout
                        .read_exact(&mut samples)
                        .map_err(|error| format!("reading from FFmpeg failed: {error}"))?;
                    Ok(RawFrame {
                        time: mark.time,
                        samples,
                    })
                });
                let is_last = frame.is_err();
                if sender.send(frame).is_err() || is_last {
                    return;
                }
            }
        });
        // The thread ends by itself when the program or the receiver does.
        drop(reader.map_err(|error| ProcessError::Failed(error.to_string()))?);
        Ok(Self { frames, process })
    }

    /// The next frame, or `None` after the last one.
    pub(crate) fn next_frame(&mut self) -> Result<Option<RawFrame>, String> {
        match self.frames.recv_timeout(process::PATIENCE) {
            Ok(frame) => frame.map(Some),
            Err(RecvTimeoutError::Disconnected) => Ok(None),
            Err(RecvTimeoutError::Timeout) => Err("FFmpeg is stuck".to_owned()),
        }
    }

    /// Ends the program and returns its error messages.
    pub(crate) fn into_messages(self) -> String {
        let Self {
            frames,
            mut process,
        } = self;
        drop(frames);
        process.kill()
    }
}

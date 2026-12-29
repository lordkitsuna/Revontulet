//! Running a program and collecting what it says.

use std::io;
use std::io::BufRead;
use std::io::BufReader;
use std::io::Read;
use std::process::Child;
use std::process::ChildStdout;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Stdio;
use std::sync::mpsc;
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::thread::JoinHandle;
use std::time::Duration;

/// A program that says nothing for this long is stuck.
pub(crate) const PATIENCE: Duration = Duration::from_secs(120);

/// Longer lines are cut.
const MAX_LINE: u64 = 4096;

/// How many error lines to keep.
const MAX_MESSAGES: usize = 5;

/// Why a program did not do its work.
#[derive(Debug)]
pub(crate) enum ProcessError {
    /// The program is not installed.
    Missing,
    /// Anything else, readable.
    Failed(String),
}

/// A running program. Dropping it ends the program.
#[derive(Debug)]
pub(crate) struct Process {
    child: Child,
    /// Reads the error output and returns its first lines.
    messages: Option<JoinHandle<Vec<String>>>,
}

impl Process {
    /// Starts a program. `on_error_line` sees each line of its error output
    /// and returns whether that was a message for people.
    pub(crate) fn start(
        command: &mut Command,
        mut on_error_line: impl FnMut(&str) -> bool + Send + 'static,
    ) -> Result<(Self, ChildStdout), ProcessError> {
        let mut child = command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => ProcessError::Missing,
                _ => ProcessError::Failed(format!("it does not start: {error}")),
            })?;
        let stdout = child.stdout.take().expect("the output is piped");
        let stderr = child.stderr.take().expect("the error output is piped");
        let mut process = Self {
            child,
            messages: None,
        };
        let reader = thread::Builder::new().spawn(move || {
            let mut messages = Vec::new();
            let mut stderr = BufReader::new(stderr);
            // Keeps reading to the end, or the program would block.
            while let Ok(Some(line)) = read_line(&mut stderr) {
                if on_error_line(&line) && messages.len() < MAX_MESSAGES {
                    messages.push(line);
                }
            }
            messages
        });
        // If this fails, dropping `process` ends the program.
        process.messages = Some(reader.map_err(thread_error)?);
        Ok((process, stdout))
    }

    /// Waits for the end of a program that has closed its output. Returns its
    /// status and error messages.
    pub(crate) fn finish(mut self) -> Result<(ExitStatus, String), ProcessError> {
        let status = self
            .child
            .wait()
            .map_err(|error| ProcessError::Failed(error.to_string()))?;
        Ok((status, self.take_messages()))
    }

    /// Ends the program and returns its error messages.
    pub(crate) fn kill(&mut self) -> String {
        // Fails only if the program has ended, which is what we want.
        let _ = self.child.kill();
        // Collects the ended program; nothing can be done if that fails.
        let _ = self.child.wait();
        self.take_messages()
    }

    fn take_messages(&mut self) -> String {
        let messages = self.messages.take().map(JoinHandle::join);
        messages.and_then(Result::ok).unwrap_or_default().join("; ")
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Runs a program and passes each line of its output to `on_line`.
pub(crate) fn run(
    command: &mut Command,
    mut on_line: impl FnMut(&str) -> Result<(), String>,
) -> Result<(), ProcessError> {
    let (mut process, stdout) = Process::start(command, |_| true)?;
    let (sender, lines) = mpsc::sync_channel::<String>(1024);
    let reader = thread::Builder::new().spawn(move || {
        let mut stdout = BufReader::new(stdout);
        while let Ok(Some(line)) = read_line(&mut stdout) {
            if sender.send(line).is_err() {
                return;
            }
        }
    });
    // Ends by itself when the program or the receiver goes away.
    drop(reader.map_err(thread_error)?);
    loop {
        match lines.recv_timeout(PATIENCE) {
            Ok(line) => on_line(&line).map_err(ProcessError::Failed)?,
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                process.kill();
                return Err(ProcessError::Failed("it is stuck".to_owned()));
            }
        }
    }
    let (status, messages) = process.finish()?;
    if status.success() {
        return Ok(());
    }
    Err(ProcessError::Failed(if messages.is_empty() {
        status.to_string()
    } else {
        messages
    }))
}

fn thread_error(error: io::Error) -> ProcessError {
    ProcessError::Failed(format!("cannot start a thread: {error}"))
}

/// The next line without its end, or `None` at the end of the output.
fn read_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = Vec::new();
    if reader.take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&line).trim_end().to_owned()))
}

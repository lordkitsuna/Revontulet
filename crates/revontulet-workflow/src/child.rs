//! `output`: runs a program that is to be done soon.

use std::io;
use std::io::Read;
use std::io::Write;
use std::process::Command;
use std::process::ExitStatus;
use std::process::Stdio;
use std::thread;
use std::time::Duration;
use std::time::Instant;

/// Far longer than FFmpeg takes for one picture, or to look at a file on a slow drive.
const LIMIT: Duration = Duration::from_secs(60);

/// What a program said.
pub(crate) struct Output {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: String,
}

/// Runs a program with this input. Ends it if it takes too long.
pub(crate) fn output(command: &mut Command, input: Vec<u8>) -> Result<Output, String> {
    let worded = |error: io::Error| error.to_string();
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| {
            let name = command.get_program().display();
            format!("{name} does not start. Is FFmpeg installed? {error}")
        })?;
    let mut stdin = child.stdin.take().expect("it was asked for");
    let stdout = child.stdout.take().expect("it was asked for");
    let stderr = child.stderr.take().expect("it was asked for");
    // All at once, as it may wait for any of them. What it does not read shows in its status.
    thread::spawn(move || stdin.write_all(&input));
    let stdout = thread::spawn(move || read(stdout));
    let stderr = thread::spawn(move || read(stderr));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(worded)? {
            break status;
        }
        if started.elapsed() > LIMIT {
            child.kill().and_then(|()| child.wait()).map_err(worded)?;
            return Err(format!("{} took too long", command.get_program().display()));
        }
        thread::sleep(Duration::from_millis(5));
    };
    let ended = |_| "its output could not be read".to_owned();
    Ok(Output {
        status,
        stdout: stdout.join().map_err(ended)?.map_err(worded)?,
        stderr: String::from_utf8_lossy(&stderr.join().map_err(ended)?.map_err(worded)?)
            .trim()
            .to_owned(),
    })
}

/// Why a program failed: its first lines, as what follows is mostly about what the first mistake
/// led to. A program that was killed says nothing, so then it is how it ended.
pub(crate) fn reason(status: ExitStatus, messages: &str) -> String {
    const LINES: usize = 2;
    let lines: Vec<&str> = messages.trim().lines().take(LINES).collect();
    if !lines.is_empty() {
        lines.join("\n")
    } else if status.code().is_none() {
        format!("it crashed or was stopped, perhaps because the memory ran out ({status})")
    } else {
        status.to_string()
    }
}

fn read(mut from: impl Read) -> io::Result<Vec<u8>> {
    let mut all = Vec::new();
    from.read_to_end(&mut all)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_was_killed_has_a_reason() {
        let mut command = Command::new("sh");
        command.args(["-c", "kill -9 $$"]);
        let output = output(&mut command, Vec::new()).expect("it starts");
        let reason = reason(output.status, &output.stderr);
        assert!(reason.contains("memory ran out"), "{reason}");
        assert!(reason.contains("signal: 9"), "{reason}");
    }

    #[test]
    fn the_reason_is_what_it_said_first() {
        let mut command = Command::new("sh");
        command.args(["-c", "printf 'one\\ntwo\\nthree\\n' >&2; exit 3"]);
        let said = output(&mut command, Vec::new()).expect("it starts");
        assert_eq!(reason(said.status, &said.stderr), "one\ntwo", "two lines");
        let silent = reason(said.status, " \n");
        assert!(silent.contains('3'), "its number: {silent}");
    }
}

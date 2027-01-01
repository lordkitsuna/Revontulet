//! `run_program`: the program `revontulet`, with or without plugins.

use std::env;
use std::ffi::OsString;
use std::io;
use std::io::IsTerminal;
use std::io::Write;
use std::num::NonZeroUsize;
use std::ops::ControlFlow;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;
use std::time::Instant;

use revontulet::Plugin;

use crate::compare;
use crate::compare::Comparison;
use crate::files::Files;
use crate::plugins;
use crate::run;
use crate::run::Progress;
use crate::setting_info::Input;
use crate::steps;
use crate::workflow;
use crate::workflow::Workflow;

const USAGE: &str = "\
revontulet run FILE     does what a workflow file says
revontulet check FILE   looks for mistakes in it
revontulet compare NEW ORIGINAL [every=10]
                        measures how much a video differs from its original, here in
                        each tenth frame
revontulet steps        lists all steps
revontulet help STEP    explains a step and its settings
revontulet gpus         lists the GPUs, and how to choose one";

/// The program `revontulet` with the steps of these plugins besides its own. It takes its commands
/// from the command line. This is all of a program with a plugin:
///
/// ```no_run
/// use std::process::ExitCode;
///
/// # mod my_plugin {
/// #     pub fn plugin() -> revontulet_workflow::Plugin {
/// #         revontulet_workflow::Plugin::new("mine")
/// #     }
/// # }
/// fn main() -> ExitCode {
///     revontulet_workflow::run_program(&[my_plugin::plugin()])
/// }
/// ```
pub fn run_program(plugins: &[Plugin]) -> ExitCode {
    if let Err(text) = plugins::add_plugins(plugins) {
        eprintln!("{text}");
        return ExitCode::FAILURE;
    }
    let arguments: Result<Vec<String>, _> =
        env::args_os().skip(1).map(OsString::into_string).collect();
    let Ok(arguments) = arguments else {
        eprintln!("names of workflow files have to be text");
        return ExitCode::FAILURE;
    };
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let result = match words.as_slice() {
        ["run", file] => run_file(file),
        ["check", file] => check_file(file),
        ["compare", new, original] => compare_files(new, original, NonZeroUsize::MIN),
        ["compare", new, original, every] => {
            every_of(every).and_then(|every| compare_files(new, original, every))
        }
        ["steps"] => print(&list_steps()),
        ["gpus"] => list_gpus().and_then(|text| print(&text)),
        ["help", step] => explain(step).and_then(|text| print(&text)),
        [] | ["help" | "--help" | "-h"] => print(USAGE),
        _ => Err(format!("that is not a command. These are:\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(text) => {
            eprintln!("{text}");
            ExitCode::FAILURE
        }
    }
}

fn print(text: &str) -> Result<(), String> {
    // A reader such as `head` may have left.
    match writeln!(io::stdout(), "{text}") {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}

fn read(file: &str) -> Result<(Workflow, &Path), String> {
    let path = Path::new(file);
    let text = workflow::read_file(path).map_err(|error| format!("{file}: {error}"))?;
    let workflow = text
        .parse()
        .map_err(|problem| format!("{file}, {problem}"))?;
    Ok((workflow, path.parent().unwrap_or(Path::new(""))))
}

fn check_file(file: &str) -> Result<(), String> {
    let (workflow, folder) = read(file)?;
    run::check(&workflow, folder, &Files::all()).map_err(|problem| format!("{file}, {problem}"))?;
    print(&format!("{file}: no mistakes found"))
}

fn run_file(file: &str) -> Result<(), String> {
    let (workflow, folder) = read(file)?;
    let mut shown = Shown::new();
    run::run(&workflow, folder, &Files::all(), |progress| {
        shown.tell(&progress);
        ControlFlow::Continue(())
    })
    .map_err(|problem| format!("{file}, {problem}"))
}

fn list_gpus() -> Result<String, String> {
    let gpus = revontulet::gpus().map_err(|error| error.to_string())?;
    if gpus.is_empty() {
        return Ok("There is no GPU with Vulkan 1.3, so the CPU does all the work.".to_owned());
    }
    let mut text = String::new();
    for (place, gpu) in gpus.iter().enumerate() {
        let mark = if gpu.is_chosen { " (in use)" } else { "" };
        let codecs = if gpu.codecs.is_empty() {
            "no video".to_owned()
        } else {
            gpu.codecs.join(", ")
        };
        text.push_str(&format!(
            "{}. {}{mark}\n   driver: {}\n   decodes: {codecs}\n",
            place + 1,
            gpu.name,
            gpu.driver
        ));
    }
    if gpus.iter().all(|gpu| !gpu.is_chosen) {
        text.push_str("REVONTULET_GPU asks for one that is not there.\n");
    }
    text.push_str(
        "To use another one, set REVONTULET_GPU to its number or to a part of its name:\n\
         REVONTULET_GPU=1 revontulet run FILE",
    );
    Ok(text)
}

fn every_of(word: &str) -> Result<NonZeroUsize, String> {
    word.strip_prefix("every=")
        .and_then(|number| number.parse().ok())
        .ok_or_else(|| format!("`{word}` should be like `every=10`, to measure each tenth frame"))
}

fn compare_files(new: &str, original: &str, every: NonZeroUsize) -> Result<(), String> {
    let mut shown = Shown::new();
    let compared = compare::compare(
        Path::new(new),
        Path::new(original),
        &Files::all(),
        every,
        |progress| {
            shown.tell(&progress);
            ControlFlow::Continue(())
        },
    )?;
    print(&table(&compared))
}

fn table(compared: &Comparison) -> String {
    let mut text = format!(
        "{:12} {:>9} {:>9} {:>9}  {}\n",
        "", "mean", "worst 5%", "worst", "in frame"
    );
    for score in &compared.scores {
        text.push_str(&format!(
            "{:12} {:9.3} {:9.3} {:9.3}  {}\n",
            score.name, score.mean, score.worst_twentieth, score.worst, score.worst_frame
        ));
    }
    text.push('\n');
    for score in &compared.scores {
        if !score.about.is_empty() {
            text.push_str(&format!("{}\n", wrapped(score.about, 0)));
        }
    }
    for reason in &compared.left_out {
        text.push_str(&format!("{}\n", wrapped(reason, 0)));
    }
    text.trim_end().to_owned()
}

/// Shows progress: on one line in a terminal, and now and then a line elsewhere.
struct Shown {
    started: Instant,
    last: Option<Instant>,
    /// Whether the line about the last frame is there.
    is_ended: bool,
    pause: Duration,
    end: char,
}

impl Shown {
    fn new() -> Self {
        let is_terminal = io::stderr().is_terminal();
        Self {
            started: Instant::now(),
            last: None,
            is_ended: false,
            pause: Duration::from_secs(if is_terminal { 1 } else { 30 }),
            end: if is_terminal { '\r' } else { '\n' },
        }
    }

    fn tell(&mut self, progress: &Progress<'_>) {
        let is_last = progress.done == progress.frame_count;
        if is_last && self.is_ended {
            return;
        }
        self.is_ended = is_last;
        if !is_last && self.last.is_some_and(|last| last.elapsed() < self.pause) {
            return;
        }
        self.last = Some(Instant::now());
        #[expect(clippy::cast_precision_loss, reason = "it is only shown")]
        let rate = progress.done as f64 / self.started.elapsed().as_secs_f64().max(0.001);
        let end = if is_last { '\n' } else { self.end };
        eprint!(
            "{}: {} of {} frames, {rate:.1} a second   {end}",
            progress.file.display(),
            progress.done,
            progress.frame_count
        );
        if is_last {
            self.started = Instant::now();
            self.last = None;
        }
    }
}

fn list_steps() -> String {
    let mut text = String::new();
    let mut groups: Vec<&str> = Vec::new();
    for step in steps::steps() {
        if !groups.contains(&step.group) {
            groups.push(step.group);
        }
    }
    for group in groups {
        text.push_str(&format!("\n{group}\n"));
        for step in steps::steps().filter(|step| step.group == group) {
            let paragraph = step.about.lines().next().unwrap_or_default();
            let about = paragraph.split_inclusive(". ").next().unwrap_or_default();
            text.push_str(&format!("  {:26} {}\n", step.name, about.trim()));
        }
    }
    text
}

fn explain(name: &str) -> Result<String, String> {
    let step = steps::steps()
        .find(|step| step.name == name)
        .ok_or_else(|| format!("{}. `revontulet steps` lists them", steps::no_step(name)))?;
    let mut text = format!("{name}\n{}\n", wrapped(step.about, 2));
    for setting in step.settings() {
        let default = match &setting.default {
            Some(default) if default.is_empty() => "nothing if left out".to_owned(),
            Some(default) => format!("{default} if left out"),
            None => "needed".to_owned(),
        };
        text.push_str(&format!("\n  {} ({default})\n", setting.name));
        if !setting.about.is_empty() {
            text.push_str(&format!("{}\n", wrapped(setting.about, 6)));
        }
        text.push_str(&format!(
            "{}\n",
            wrapped(&format!("Takes {}.", setting.takes()), 6)
        ));
        let input = match &setting.input {
            Input::OrNone(input) => input,
            input => input,
        };
        if let Input::Choice(choices) = input {
            for choice in *choices {
                let about = format!("{}: {}", choice.name, choice.about);
                text.push_str(&format!("{}\n", wrapped(&about, 8)));
            }
        }
    }
    Ok(text)
}

/// Breaks a text into lines of 90 letters, with spaces before each.
fn wrapped(text: &str, spaces: usize) -> String {
    const WIDTH: usize = 90;
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut line = " ".repeat(spaces);
        for word in paragraph.split_whitespace() {
            if line.chars().count() + word.chars().count() >= WIDTH && !line.trim().is_empty() {
                lines.push(line);
                line = " ".repeat(spaces);
            }
            if !line.trim().is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.push(line);
    }
    lines.join("\n")
}

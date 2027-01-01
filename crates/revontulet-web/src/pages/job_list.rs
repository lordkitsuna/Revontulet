//! What runs, waits and is done.

use std::time::Duration;

use maud::Markup;
use maud::html;

use crate::jobs::Job;
use crate::jobs::Status;

pub(crate) fn job_list(jobs: &[Job]) -> Markup {
    html! {
        h2 { "Jobs" }
        @if jobs.is_empty() {
            p { "Nothing runs. Jobs go on when you close this page." }
        }
        ul {
            @for job in jobs {
                li {
                    b { (job.name) }
                    (status(job))
                    button type="button" data-job=(job.number) {
                        (if job.status.is_over() { "Clear" } else { "Stop" })
                    }
                }
            }
        }
    }
}

fn status(job: &Job) -> Markup {
    html! {
        @match &job.status {
            _ if job.is_stopped && !job.status.is_over() => span { "stops in a moment" },
            Status::Waiting => span { "waits for its turn" },
            Status::Preparing => span { "reads the files" },
            Status::Running(running) => {
                progress max=(running.frame_count) value=(running.done) {}
                span {
                    (running.file.file_name().unwrap_or_default().to_string_lossy()) ": " (running.done) " of " (running.frame_count) " frames"
                    @if let Some(rate) = running.rate() { ", " (format!("{rate:.1}")) " a second" }
                    @if let Some(left) = running.left() { ", " (length(left)) " left" }
                }
            },
            Status::Done { took } => span.done { "done in " (length(*took)) },
            Status::Stopped => span { "stopped" },
            Status::Failed(reason) => span.refusal { (reason) },
        }
    }
}

fn length(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    if hours > 0 {
        format!("{hours} h {minutes} min")
    } else if minutes > 0 {
        format!("{minutes} min {} s", seconds % 60)
    } else {
        format!("{seconds} s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_are_short() {
        for (seconds, text) in [(5, "5 s"), (65, "1 min 5 s"), (7265, "2 h 1 min")] {
            assert_eq!(length(Duration::from_secs(seconds)), text, "{seconds}");
        }
    }
}

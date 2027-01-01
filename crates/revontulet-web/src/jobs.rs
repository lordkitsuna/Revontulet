//! `Jobs`: workflows that wait, run or are done. One runs at a time.

use std::collections::VecDeque;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Condvar;
use std::sync::Mutex;
use std::sync::MutexGuard;
use std::thread;
use std::time::Duration;
use std::time::Instant;

use revontulet_workflow::Files;
use revontulet_workflow::Progress;
use revontulet_workflow::Workflow;

/// The most jobs that wait.
const MOST_WAITING: usize = 200;

/// How many that are over stay in the list.
const MOST_OVER: usize = 50;

/// The list of jobs. It goes when the program ends.
#[derive(Default)]
pub(crate) struct Jobs {
    list: Mutex<List>,
    is_changed: Condvar,
}

#[derive(Default)]
struct List {
    last_number: u64,
    jobs: VecDeque<Job>,
    is_ending: bool,
}

/// A workflow that was started.
#[derive(Clone)]
pub(crate) struct Job {
    pub(crate) number: u64,
    pub(crate) name: String,
    pub(crate) status: Status,
    workflow: Arc<Workflow>,
    folder: PathBuf,
    pub(crate) is_stopped: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum Status {
    Waiting,
    /// It reads the files and makes the first frames.
    Preparing,
    Running(Running),
    Done {
        took: Duration,
    },
    Stopped,
    Failed(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Running {
    /// The file that is being saved.
    pub(crate) file: PathBuf,
    pub(crate) done: usize,
    pub(crate) frame_count: usize,
    /// When the first frame of this file was done.
    pub(crate) since: Instant,
    first: usize,
}

impl Running {
    /// Frames a second, once that can be said.
    pub(crate) fn rate(&self) -> Option<f64> {
        let seconds = self.since.elapsed().as_secs_f64();
        #[expect(clippy::cast_precision_loss, reason = "it is only shown")]
        let frames = self.done.saturating_sub(self.first) as f64;
        (seconds > 1.0 && frames > 0.0).then_some(frames / seconds)
    }

    /// How long it still takes, if it goes on like this. Not for the first frames, for which slow
    /// filters make many others.
    pub(crate) fn left(&self) -> Option<Duration> {
        const FIRST: usize = 20;
        if self.done.saturating_sub(self.first) < FIRST {
            return None;
        }
        #[expect(clippy::cast_precision_loss, reason = "it is only shown")]
        let frames = self.frame_count.saturating_sub(self.done) as f64;
        Duration::try_from_secs_f64(frames / self.rate()?).ok()
    }
}

impl Status {
    pub(crate) fn is_over(&self) -> bool {
        matches!(self, Self::Done { .. } | Self::Stopped | Self::Failed(_))
    }
}

impl Jobs {
    /// Starts the thread that runs them, until `end`.
    pub(crate) fn start(files: Arc<Files>) -> Arc<Self> {
        let jobs = Arc::new(Self::default());
        let runner = Arc::clone(&jobs);
        thread::spawn(move || runner.run_all(&files));
        jobs
    }

    pub(crate) fn add(
        &self,
        name: String,
        workflow: Workflow,
        folder: PathBuf,
    ) -> Result<(), String> {
        let mut list = self.list();
        if list.is_ending {
            return Err("the program ends".to_owned());
        }
        let waiting = list.jobs.iter().filter(|job| !job.status.is_over()).count();
        if waiting >= MOST_WAITING {
            return Err(format!("{MOST_WAITING} jobs wait already"));
        }
        list.last_number += 1;
        let number = list.last_number;
        list.jobs.push_back(Job {
            number,
            name,
            status: Status::Waiting,
            workflow: Arc::new(workflow),
            folder,
            is_stopped: false,
        });
        self.is_changed.notify_one();
        Ok(())
    }

    /// The jobs as they are now, with the newest first.
    pub(crate) fn all(&self) -> Vec<Job> {
        self.list().jobs.iter().rev().cloned().collect()
    }

    /// Stops a job. One that is over goes from the list.
    pub(crate) fn stop(&self, number: u64) {
        let mut list = self.list();
        list.jobs
            .retain(|job| job.number != number || !job.status.is_over());
        if let Some(job) = list.jobs.iter_mut().find(|job| job.number == number) {
            job.is_stopped = true;
            if matches!(job.status, Status::Waiting) {
                job.status = Status::Stopped;
            }
        }
    }

    /// Stops all jobs, and waits for the running one to clean up after itself.
    pub(crate) fn end(&self) {
        const MOST_WAIT: Duration = Duration::from_secs(10);
        let mut list = self.list();
        list.is_ending = true;
        for job in &mut list.jobs {
            job.is_stopped = true;
            if matches!(job.status, Status::Waiting) {
                job.status = Status::Stopped;
            }
        }
        self.is_changed.notify_all();
        let is_busy = |list: &mut List| list.jobs.iter().any(|job| !job.status.is_over());
        // After that time it ends anyway, and leaves an unfinished file.
        drop(self.is_changed.wait_timeout_while(list, MOST_WAIT, is_busy));
    }

    fn list(&self) -> MutexGuard<'_, List> {
        self.list.lock().expect("nothing panics while it is locked")
    }

    fn run_all(&self, files: &Files) {
        while let Some(job) = self.next() {
            let started = Instant::now();
            // On a thread of its own, so that a mistake in a filter ends this job and no other.
            let result = thread::scope(|scope| {
                let running = scope.spawn(|| {
                    revontulet_workflow::run(&job.workflow, &job.folder, files, |progress| {
                        self.tell(job.number, &progress)
                    })
                });
                running.join()
            });
            let mut list = self.list();
            if let Some(job) = list.jobs.iter_mut().find(|one| one.number == job.number) {
                job.status = match result {
                    Ok(Ok(())) => Status::Done {
                        took: started.elapsed(),
                    },
                    Ok(Err(_)) if job.is_stopped => Status::Stopped,
                    Ok(Err(problem)) => Status::Failed(problem.to_string()),
                    Err(_) => Status::Failed("something went wrong inside of a filter".to_owned()),
                };
            }
            let over = list.jobs.iter().filter(|job| job.status.is_over()).count();
            for _ in MOST_OVER..over {
                if let Some(oldest) = list.jobs.iter().position(|job| job.status.is_over()) {
                    list.jobs.remove(oldest);
                }
            }
            self.is_changed.notify_all();
        }
    }

    /// Waits for a job. `None` once the program ends.
    fn next(&self) -> Option<Job> {
        let mut list = self.list();
        loop {
            if list.is_ending {
                return None;
            }
            let mut waiting = list.jobs.iter_mut();
            if let Some(job) = waiting.find(|job| matches!(job.status, Status::Waiting)) {
                job.status = Status::Preparing;
                return Some(job.clone());
            }
            list = self
                .is_changed
                .wait(list)
                .expect("nothing panics while it is locked");
        }
    }

    fn tell(&self, number: u64, progress: &Progress<'_>) -> ControlFlow<()> {
        let mut list = self.list();
        let Some(job) = list.jobs.iter_mut().find(|job| job.number == number) else {
            return ControlFlow::Break(());
        };
        match &mut job.status {
            Status::Running(running) if running.file == progress.file => {
                running.done = progress.done;
            }
            status => {
                *status = Status::Running(Running {
                    file: progress.file.to_owned(),
                    done: progress.done,
                    frame_count: progress.frame_count,
                    since: Instant::now(),
                    first: progress.done,
                });
            }
        }
        if job.is_stopped {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::Path;
    use std::process;

    use super::*;

    /// Jobs in a folder of their own, which goes with them.
    struct Setting {
        jobs: Arc<Jobs>,
        folder: PathBuf,
    }

    impl Setting {
        fn new(test: &str) -> Self {
            let folder = env::temp_dir().join(format!("revontulet-jobs-{test}-{}", process::id()));
            for part in ["a", "b"] {
                fs::create_dir_all(folder.join(part)).expect("a temporary folder");
            }
            let clip = Path::new(env!("CARGO_MANIFEST_DIR"));
            let clip = clip.join("../../testdata/video/h264_bframes.mkv");
            fs::copy(clip, folder.join("in.mkv")).expect("the test clip is there");
            Self {
                jobs: Jobs::start(Arc::new(Files::all())),
                folder,
            }
        }

        fn add(&self, text: &str) {
            let workflow = text.parse().expect("the text is right");
            let added = self
                .jobs
                .add(text.to_owned(), workflow, self.folder.clone());
            added.expect("there is room");
        }

        /// Waits until this is so for the jobs, with the first one first.
        fn wait(&self, what: &str, is_so: impl Fn(&[Job]) -> bool) -> Vec<Job> {
            let begun = Instant::now();
            loop {
                let mut jobs = self.jobs.all();
                jobs.reverse();
                if is_so(&jobs) {
                    return jobs;
                }
                let now: Vec<&Status> = jobs.iter().map(|job| &job.status).collect();
                assert!(begun.elapsed() < Duration::from_secs(60), "{what}: {now:?}");
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for Setting {
        fn drop(&mut self) {
            self.jobs.end();
            // A folder left behind in the temporary folder does no harm.
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    const SLOW: &str = "open in.mkv\nresize 1280 720\nsave slow.mkv speed=placebo";

    #[test]
    fn jobs_run_in_order_and_can_be_stopped() {
        let setting = Setting::new("order");
        setting.add(SLOW);
        setting.add("open in.mkv\nsave never.mkv");
        setting.add("open in.mkv\nsave last.mkv speed=ultrafast");
        let is_running = |jobs: &[Job]| matches!(jobs[0].status, Status::Running(_));
        let jobs = setting.wait("the first runs", is_running);
        assert!(
            matches!(jobs[1].status, Status::Waiting),
            "{:?}",
            jobs[1].status
        );
        setting.jobs.stop(jobs[1].number);
        setting.jobs.stop(jobs[0].number);
        let jobs = setting.wait("all are over", |jobs| {
            jobs.iter().all(|job| job.status.is_over())
        });
        assert!(
            matches!(jobs[0].status, Status::Stopped),
            "{:?}",
            jobs[0].status
        );
        assert!(
            matches!(jobs[1].status, Status::Stopped),
            "{:?}",
            jobs[1].status
        );
        assert!(
            matches!(jobs[2].status, Status::Done { .. }),
            "{:?}",
            jobs[2].status
        );
        let mut files: Vec<_> = fs::read_dir(&setting.folder)
            .expect("it is there")
            .map(|entry| entry.expect("it can be read").file_name())
            .collect();
        files.sort();
        assert_eq!(
            files,
            ["a", "b", "in.mkv", "last.mkv"],
            "nothing unfinished"
        );
        setting.jobs.stop(jobs[0].number);
        assert_eq!(setting.jobs.all().len(), 2, "cleared");
    }

    #[test]
    fn files_of_one_name_are_told_apart() {
        let setting = Setting::new("names");
        setting.add(
            "open in.mkv\nsave a/o.mkv speed=ultrafast\ntrim to=5\n\
             save b/o.mkv speed=ultrafast audio=none",
        );
        setting.wait(
            "the second one runs with its own length",
            |jobs| match &jobs[0].status {
                Status::Running(running) => running.frame_count == 5 && running.done <= 5,
                Status::Failed(reason) => panic!("{reason}"),
                _ => false,
            },
        );
    }

    #[test]
    fn the_end_stops_what_runs() {
        let setting = Setting::new("end");
        setting.add(SLOW);
        setting.wait("it runs", |jobs| {
            matches!(jobs[0].status, Status::Running(_))
        });
        setting.jobs.end();
        assert!(
            setting.jobs.all()[0].status.is_over(),
            "before the program goes"
        );
        assert!(
            !setting.folder.join("slow.mkv").exists(),
            "nothing half done"
        );
    }
}

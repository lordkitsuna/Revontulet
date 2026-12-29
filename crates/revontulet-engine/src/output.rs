//! Renders a clip on several threads.

use std::num::NonZeroUsize;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::RenderSettings;
use revontulet_api::Result;
use revontulet_api::internals::MemoryUse;

use crate::scheduler::Scheduler;
use crate::sync::Arc;
use crate::sync::thread;

/// Renders frames of a clip on several threads, and one more for each source,
/// and hands them out in the order
/// asked for. After an error it ends.
///
/// Dropping it cancels the rest: it starts nothing new, waits for the filter
/// calls that are running, and frees all frames it holds.
#[derive(Debug)]
pub struct Output {
    // Shared with the worker threads.
    scheduler: Arc<Scheduler>,
    workers: Vec<thread::JoinHandle<()>>,
}

impl Output {
    /// Starts rendering the frames of `clip` listed in `order`. A frame may be
    /// listed more than once.
    ///
    /// # Errors
    /// If the graph is invalid, `clip` lacks a listed frame, a filter panics in
    /// [`Filter::gpu`](revontulet_api::Filter::gpu), there is no GPU although
    /// `settings` requires it, or the system cannot start a thread.
    pub fn start(clip: &Clip, order: Vec<usize>, settings: &RenderSettings) -> Result<Self> {
        let threads = settings
            .threads
            .or_else(|| std::thread::available_parallelism().ok())
            .map_or(1, NonZeroUsize::get);
        let scheduler = Scheduler::try_new(clip, order, threads, settings)?;
        let mut output = Self {
            scheduler: Arc::new(scheduler),
            workers: Vec::with_capacity(threads),
        };
        for _ in 0..threads {
            output.spawn(|scheduler| scheduler.work())?;
        }
        for source in 0..output.scheduler.source_count() {
            output.spawn(move |scheduler| scheduler.serve(source))?;
        }
        Ok(output)
    }

    fn spawn(&mut self, run: impl FnOnce(&Scheduler) + Send + 'static) -> Result<()> {
        let scheduler = Arc::clone(&self.scheduler);
        let worker = thread::Builder::new()
            .name("revontulet".to_owned())
            .spawn(move || run(&scheduler))
            .map_err(|error| Error::Io {
                action: "starting a render thread",
                source: std::sync::Arc::new(error),
            })?;
        self.workers.push(worker);
        Ok(())
    }

    /// Counts the bytes of all frames of this render, also those handed out.
    #[must_use]
    pub fn memory(&self) -> &std::sync::Arc<MemoryUse> {
        self.scheduler.memory()
    }

    /// The same for the GPU's memory, where the pictures between passes count as
    /// well. `None` if this render does not use it.
    #[must_use]
    pub fn gpu_memory(&self) -> Option<&std::sync::Arc<MemoryUse>> {
        self.scheduler.gpu_memory()
    }
}

impl Iterator for Output {
    type Item = Result<Frame>;

    fn next(&mut self) -> Option<Result<Frame>> {
        self.scheduler.next_frame()
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.scheduler.stop();
        for worker in self.workers.drain(..) {
            // A worker only panics from a bug in the engine. `next` has
            // reported that already, and a second panic here would abort.
            let _ = worker.join();
        }
    }
}

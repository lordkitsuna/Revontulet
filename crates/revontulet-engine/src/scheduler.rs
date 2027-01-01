//! Decides which filter runs next.
//!
//! Every frame of every clip that is being made is a job. A job never waits on
//! a thread: it counts its missing inputs, and joins the ready queue when the
//! count reaches zero. All decisions happen under one lock, and no filter ever
//! runs while it is held.
//!
//! Sources are different: a decoder keeps state, so each source has a thread of
//! its own that reads the wanted frames, in rising order where it can. Before it
//! leaves frames out or goes back, it waits for calls of `Filter::request` for
//! outputs that are not later (docs/decisions/0019).

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Frame;
use revontulet_api::GpuUse;
use revontulet_api::Inputs;
use revontulet_api::RenderSettings;
use revontulet_api::Result;
use revontulet_api::internals;
use revontulet_api::internals::FrameRequest;
use revontulet_api::internals::Maker;
use revontulet_api::internals::MemoryUse;
use revontulet_vulkan::GpuError;

use crate::cache::Cache;
use crate::filter_call;
use crate::gpu::Gpu;
use crate::gpu::failure;
use crate::gpu::transfer;
use crate::graph::GpuRole;
use crate::graph::Graph;
use crate::main_memory_output;
use crate::sync::Condvar;
use crate::sync::Mutex;
use crate::sync::MutexGuard;

const LOCK: &str = "no engine code panics while it holds the lock";
const LISTED: &str = "a job stays listed until it is finished";

/// One frame of one clip in the graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct JobKey {
    pub(crate) node: usize,
    pub(crate) frame: usize,
}

#[derive(Debug)]
pub(crate) struct Scheduler {
    graph: Graph,
    /// Where GPU filters work. `None` if the CPU does everything.
    gpu: Option<Gpu>,
    /// The output frames to make, in order. "Position" means a place in it.
    order: Vec<usize>,
    /// Shared with every frame, because frames may outlive the render.
    memory: std::sync::Arc<MemoryUse>,
    memory_budget: usize,
    gpu_memory_budget: usize,
    /// What a frame takes on its way to the output, at the step where it is largest.
    frame_bytes: usize,
    /// How many output frames may be started but not handed out yet.
    max_in_flight: usize,
    /// The nodes that are sources. "Source" means a place in this list.
    sources: Vec<SourceNode>,
    state: Mutex<State>,
    /// Signalled when jobs become ready, and on stopping.
    work_ready: Condvar,
    /// Signalled when an output frame is finished, and on stopping.
    output_ready: Condvar,
}

#[derive(Debug)]
struct SourceNode {
    node: usize,
    /// Signalled when frames are wanted and a job got further, and on stopping.
    wanted: Condvar,
}

#[derive(Debug)]
struct State {
    jobs: HashMap<JobKey, Job>,
    /// Jobs that can run, in the order of their turns.
    ready: BTreeMap<Turn, JobKey>,
    /// Numbers the jobs in `ready`.
    arrivals: u64,
    /// Jobs added to `ready` that no worker has been woken for.
    unannounced: usize,
    /// The frames wanted from each source node.
    wanted: HashMap<usize, BTreeSet<usize>>,
    cache: Cache,
    /// Output positions below this one are started.
    started: usize,
    /// Output positions below this one are handed out.
    delivered: usize,
    /// Finished output frames, by position.
    finished: HashMap<usize, Result<Frame>>,
    /// How far each node is from the output.
    depths: Vec<usize>,
    /// Nothing may start any more, and all lists are empty.
    stopped: bool,
    /// The last frame or an error has been handed out.
    ended: bool,
    /// Frames of nodes below this one are not kept: only the output reads them.
    first_cached_node: usize,
    /// A worker died from a bug in the engine.
    worker_lost: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Turn {
    /// Filters that still have to name their inputs go first: that takes little
    /// time, and sources wait for it.
    knows_inputs: bool,
    /// Then those for the earliest output frame.
    position: usize,
    /// Then those nearest to the output: they let go of frames, while those further away make
    /// more of them.
    depth: usize,
    arrival: u64,
}

#[derive(Debug)]
struct Job {
    /// The earliest output position that needs this job.
    position: usize,
    stage: Stage,
    /// The inputs that are ready. `None` while a worker uses them.
    inputs: Option<Inputs>,
    /// How many requested inputs are not ready.
    missing: usize,
    /// The failed input that was requested first, if any failed.
    failure: Option<Failure>,
    waiters: Vec<Waiter>,
}

#[derive(Debug)]
struct Failure {
    /// Place in the filter's requests.
    place: usize,
    error: Error,
}

/// What a job does when it runs next.
#[derive(Clone, Copy, Debug)]
enum Stage {
    Request,
    RequestMore,
    Render,
}

/// Who wants the result of a job.
#[derive(Clone, Copy, Debug)]
enum Waiter {
    Output {
        position: usize,
    },
    Job {
        key: JobKey,
        request: FrameRequest,
        /// Place in that filter's requests.
        place: usize,
    },
}

/// What running a job led to.
enum Outcome {
    /// It needs these frames before its next stage.
    Wants {
        requests: Vec<FrameRequest>,
        inputs: Inputs,
        next: Stage,
    },
    Finished(Result<Frame>),
}

impl Scheduler {
    pub(crate) fn try_new(
        clip: &Clip,
        order: Vec<usize>,
        threads: usize,
        settings: &RenderSettings,
    ) -> Result<Self> {
        let mut graph = Graph::try_new(clip)?;
        if settings.gpu != GpuUse::Off {
            graph.find_gpu_filters()?;
        }
        let gpu = open_gpu(&graph, &settings.gpu)?;
        let mut first_cached_node = Graph::OUTPUT + 1;
        if gpu.is_some() {
            graph = Graph::try_new(&main_memory_output::wrap(clip))?;
            graph.find_gpu_filters()?;
            first_cached_node += 1;
        }
        let frame_count = clip.info().frame_count;
        if let Some(&frame) = order.iter().find(|&&frame| frame >= frame_count) {
            // The caller stands where a filter would, with `clip` as input 0.
            return Err(Error::out_of_range(0, frame, frame_count));
        }
        let mut wanted = HashMap::new();
        let mut sources = Vec::new();
        for node in graph.sources() {
            wanted.insert(node, BTreeSet::new());
            sources.push(SourceNode {
                node,
                wanted: Condvar::new(),
            });
        }
        let depths = graph.depths();
        let frame_bytes = graph.largest_frame();
        let scheduler = Self {
            graph,
            gpu,
            order,
            memory: std::sync::Arc::default(),
            memory_budget: settings.memory_budget,
            gpu_memory_budget: settings.gpu_memory_budget,
            frame_bytes,
            // Twice the threads, so that one slow frame leaves others to do.
            max_in_flight: threads.saturating_mul(2),
            sources,
            state: Mutex::new(State::new(
                Cache::new(settings.cache),
                wanted,
                first_cached_node,
                depths,
            )),
            work_ready: Condvar::new(),
            output_ready: Condvar::new(),
        };
        scheduler.start_output_frames(&mut scheduler.lock());
        Ok(scheduler)
    }

    pub(crate) fn memory(&self) -> &std::sync::Arc<MemoryUse> {
        &self.memory
    }

    pub(crate) fn gpu_memory(&self) -> Option<&std::sync::Arc<MemoryUse>> {
        self.gpu.as_ref().map(Gpu::memory)
    }

    /// Runs jobs until the render stops. Every worker thread calls this once.
    pub(crate) fn work(&self) {
        let _notice = LossNotice { scheduler: self };
        let mut state = self.lock();
        while !state.stopped {
            let Some((_, key)) = state.ready.pop_first() else {
                state = self.work_ready.wait(state).expect(LOCK);
                continue;
            };
            let job = state.jobs.get_mut(&key).expect(LISTED);
            let stage = job.stage;
            let inputs = job.inputs.take();
            drop(state);

            let outcome = self.run(key, stage, inputs);

            state = self.lock();
            if state.stopped {
                break;
            }
            if internals::recorded_panic(self.graph.clip(key.node)).is_some() {
                // Everything this filter makes from now on is suspect.
                self.stop_locked(&mut state);
                break;
            }
            match outcome {
                Outcome::Wants {
                    requests,
                    inputs,
                    next,
                } => state.gather(&self.graph, key, &requests, inputs, next),
                Outcome::Finished(result) => state.finish(key, result),
            }
            self.start_output_frames(&mut state);
            self.announce(&mut state);
        }
    }

    pub(crate) fn source_count(&self) -> usize {
        self.sources.len()
    }

    /// Reads the frames wanted from one source until the render stops. One
    /// thread calls this for each source.
    pub(crate) fn serve(&self, source: usize) {
        let _notice = LossNotice { scheduler: self };
        let SourceNode { node, wanted } = &self.sources[source];
        let clip = self.graph.clip(*node);
        let Maker::Source(source) = internals::maker(clip) else {
            unreachable!("only sources are in the list");
        };
        // Opened here, because it may not be able to move between threads.
        let mut reader = None;
        // Reading on is much cheaper than going back.
        let mut next = 0;
        let mut state = self.lock();
        while !state.stopped {
            let frames = state.wanted.get_mut(node).expect("every source has a list");
            let nearest = frames.range(next..).next().or_else(|| frames.first());
            let Some(&frame) = nearest else {
                state = wanted.wait(state).expect(LOCK);
                continue;
            };
            if frame != next && state.may_ask_for_earlier(JobKey { node: *node, frame }) {
                // Whoever finishes that request announces it.
                state = wanted.wait(state).expect(LOCK);
                continue;
            }
            let frames = state.wanted.get_mut(node).expect("every source has a list");
            frames.remove(&frame);
            next = frame + 1;
            drop(state);

            // Otherwise the frame would only have to come back.
            let gpu = self.gpu.as_ref();
            let gpu_memory = gpu
                .filter(|_| self.graph.is_read_on_gpu(*node))
                .map(Gpu::memory);
            let result =
                filter_call::read(clip, source, &mut reader, frame, &self.memory, gpu_memory);

            state = self.lock();
            if state.stopped {
                break;
            }
            if internals::recorded_panic(clip).is_some() {
                self.stop_locked(&mut state);
                break;
            }
            state.finish(JobKey { node: *node, frame }, result);
            self.start_output_frames(&mut state);
            self.announce(&mut state);
        }
        // Closing the reader may take a while, for example to end a program.
        drop(state);
    }

    /// Calls the filter. Must not hold the lock.
    fn run(&self, key: JobKey, stage: Stage, inputs: Option<Inputs>) -> Outcome {
        let clip = self.graph.clip(key.node);
        let inputs = inputs.unwrap_or_else(|| internals::new_inputs(clip));
        // `None` if the filter works on the CPU, which reads main memory.
        let gpu = self.gpu.as_ref();
        let on_gpu = gpu.filter(|_| self.graph.gpu_role(key.node) != GpuRole::None);
        if on_gpu.is_none()
            && let Err(error) = transfer::to_main_memory(internals::frames(&inputs), &self.memory)
        {
            let error = filter_call::in_filter(clip, key.frame, error);
            return Outcome::Finished(Err(error));
        }
        let (requested, next) = match stage {
            Stage::Request => (filter_call::request(clip, key.frame), Stage::RequestMore),
            Stage::RequestMore => (
                match on_gpu {
                    // Whether the samples are in main memory as well depends
                    // on other filters, so none are shown.
                    Some(_) => {
                        let inputs = internals::without_samples(&inputs);
                        filter_call::request_more(clip, key.frame, &inputs)
                    }
                    None => filter_call::request_more(clip, key.frame, &inputs),
                },
                Stage::Render,
            ),
            Stage::Render => {
                let result = match on_gpu {
                    Some(gpu) => {
                        filter_call::render_on_gpu(clip, key.frame, &inputs, |shape, work| {
                            gpu.run(shape, work)
                        })
                    }
                    None => filter_call::render(clip, key.frame, &inputs, &self.memory),
                };
                return Outcome::Finished(result);
            }
        };
        match requested {
            Ok(requests) if requests.is_empty() && matches!(next, Stage::Render) => {
                self.run(key, next, Some(inputs))
            }
            Ok(requests) => Outcome::Wants {
                requests,
                inputs,
                next,
            },
            Err(error) => Outcome::Finished(Err(error)),
        }
    }

    /// Waits for the next output frame. `None` after the last frame or an
    /// error.
    pub(crate) fn next_frame(&self) -> Option<Result<Frame>> {
        let mut state = self.lock();
        loop {
            if state.ended {
                return None;
            }
            if let Some(error) = self.graph.recorded_panic() {
                state.ended = true;
                self.stop_locked(&mut state);
                return Some(Err(error.clone()));
            }
            if state.delivered == self.order.len() || state.stopped {
                state.ended = true;
                return None;
            }
            let position = state.delivered;
            if let Some(result) = state.finished.remove(&position) {
                state.delivered += 1;
                if result.is_err() {
                    state.ended = true;
                    self.stop_locked(&mut state);
                } else {
                    self.start_output_frames(&mut state);
                    self.announce(&mut state);
                }
                return Some(result);
            }
            assert!(!state.worker_lost, "a render thread died: engine bug");
            // The caller may have dropped frames since the last look.
            self.start_output_frames(&mut state);
            self.announce(&mut state);
            state = self.output_ready.wait(state).expect(LOCK);
        }
    }

    /// Starts nothing new and lets go of all frames. Running filter calls
    /// finish, and their results are dropped.
    pub(crate) fn stop(&self) {
        if let Ok(mut state) = self.state.lock() {
            self.stop_locked(&mut state);
        } else {
            // An engine bug broke the lock. Waiting threads must still wake up
            // to notice, or joining them would hang.
            self.wake_workers();
        }
    }

    fn stop_locked(&self, state: &mut State) {
        state.stopped = true;
        state.jobs.clear();
        state.ready.clear();
        for frames in state.wanted.values_mut() {
            frames.clear();
        }
        state.cache.clear();
        state.finished.clear();
        self.wake_workers();
        self.output_ready.notify_all();
    }

    fn wake_workers(&self) {
        self.work_ready.notify_all();
        for source in &self.sources {
            source.wanted.notify_all();
        }
    }

    /// Starts output frames while the limits allow. Frames in the cache make
    /// room for new ones. One output frame is always allowed, so that the
    /// render cannot get stuck.
    fn start_output_frames(&self, state: &mut State) {
        while self.is_over_budget(0) && state.cache.remove_oldest() {}
        while state.started < self.order.len() {
            let in_flight = state.started - state.delivered;
            if in_flight >= self.max_in_flight {
                return;
            }
            // Frames that are started but not finished have not taken all
            // their memory yet: count at least one frame for each.
            let unfinished = in_flight - state.finished.len();
            let expected = self.frame_bytes.saturating_mul(unfinished + 1);
            while self.is_over_budget(expected) {
                if !state.cache.remove_oldest() {
                    if in_flight > 0 {
                        return;
                    }
                    break;
                }
            }
            let position = state.started;
            state.started += 1;
            let key = JobKey {
                node: Graph::OUTPUT,
                frame: self.order[position],
            };
            state.join(key, Waiter::Output { position }, position);
        }
    }

    /// Whether `expected` more bytes would be too much, in main memory or on the
    /// GPU.
    fn is_over_budget(&self, expected: usize) -> bool {
        let is_over = |memory: &MemoryUse, budget| memory.live().saturating_add(expected) > budget;
        is_over(&self.memory, self.memory_budget)
            || self
                .gpu
                .as_ref()
                .is_some_and(|gpu| is_over(gpu.memory(), self.gpu_memory_budget))
    }

    /// Wakes one worker for each new ready job, every source with wanted
    /// frames, and whoever waits for output.
    fn announce(&self, state: &mut State) {
        for _ in 0..std::mem::take(&mut state.unannounced) {
            self.work_ready.notify_one();
        }
        for source in &self.sources {
            if !state.wanted[&source.node].is_empty() {
                source.wanted.notify_one();
            }
        }
        if state.finished.contains_key(&state.delivered) {
            self.output_ready.notify_one();
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect(LOCK)
    }
}

/// The GPU, if a filter of the graph works there and `wish` allows it.
fn open_gpu(graph: &Graph, wish: &GpuUse) -> Result<Option<Gpu>> {
    if !graph.has_gpu_filter() {
        return Ok(None);
    }
    match Gpu::open() {
        Ok(gpu) => Ok(Some(gpu)),
        // Whoever names a GPU does not want the CPU in its place.
        Err(error @ GpuError::NoSuchDevice { .. }) => Err(failure::failed(&error)),
        Err(error) if *wish == GpuUse::Required => Err(failure::failed(&error)),
        Err(_) => Ok(None),
    }
}

impl State {
    fn new(
        cache: Cache,
        wanted: HashMap<usize, BTreeSet<usize>>,
        first_cached_node: usize,
        depths: Vec<usize>,
    ) -> Self {
        Self {
            jobs: HashMap::new(),
            ready: BTreeMap::new(),
            arrivals: 0,
            unannounced: 0,
            wanted,
            cache,
            started: 0,
            delivered: 0,
            finished: HashMap::new(),
            depths,
            stopped: false,
            ended: false,
            first_cached_node,
            worker_lost: false,
        }
    }

    /// Adds `waiter` to the job for `key`. Creates the job if there is none,
    /// so that no frame is ever made twice at the same time.
    fn join(&mut self, key: JobKey, waiter: Waiter, position: usize) {
        if let Some(job) = self.jobs.get_mut(&key) {
            job.waiters.push(waiter);
            // Its turn stays: a place in `ready` is only ever taken out.
            job.position = job.position.min(position);
            return;
        }
        let job = Job {
            position,
            stage: Stage::Request,
            inputs: None,
            missing: 0,
            failure: None,
            waiters: vec![waiter],
        };
        self.jobs.insert(key, job);
        match self.wanted.get_mut(&key.node) {
            Some(frames) => {
                frames.insert(key.frame);
            }
            None => self.enqueue(key, position),
        }
    }

    /// Whether a filter call that is still to name its inputs may lead to an
    /// earlier frame than the wanted one in `key`. Several workers ask at the
    /// same time, so frame 7 can be wanted before frame 6 is, and going back for
    /// that can cost a decoder hundreds of frames.
    ///
    /// Such calls need no other job, so a source can wait for them. It cannot
    /// wait for `request_more`: that may need a frame of the same source.
    fn may_ask_for_earlier(&self, key: JobKey) -> bool {
        let position = self.jobs[&key].position;
        self.jobs.iter().any(|(other, job)| {
            matches!(job.stage, Stage::Request)
                && job.position <= position
                && !self.wanted.contains_key(&other.node)
        })
    }

    fn enqueue(&mut self, key: JobKey, position: usize) {
        let turn = Turn {
            knows_inputs: !matches!(self.jobs[&key].stage, Stage::Request),
            position,
            depth: self.depths[key.node],
            arrival: self.arrivals,
        };
        self.arrivals += 1;
        self.ready.insert(turn, key);
        self.unannounced += 1;
    }

    /// Collects the requested frames for a job, from the cache or from other
    /// jobs.
    fn gather(
        &mut self,
        graph: &Graph,
        key: JobKey,
        requests: &[FrameRequest],
        mut inputs: Inputs,
        next: Stage,
    ) {
        let position = self.jobs[&key].position;
        let mut missing = 0;
        for (place, &request) in requests.iter().enumerate() {
            let needed = JobKey {
                node: graph.input(key.node, request.input),
                frame: request.frame,
            };
            if let Some(frame) = self.cache.get(needed) {
                internals::insert(&mut inputs, request, frame);
            } else {
                missing += 1;
                let waiter = Waiter::Job {
                    key,
                    request,
                    place,
                };
                self.join(needed, waiter, position);
            }
        }
        let job = self.jobs.get_mut(&key).expect(LISTED);
        job.stage = next;
        job.inputs = Some(inputs);
        job.missing = missing;
        if missing == 0 {
            self.enqueue(key, position);
        }
    }

    /// Hands a result to everyone who waits for it.
    fn finish(&mut self, key: JobKey, result: Result<Frame>) {
        // A failure passes from job to job; a list avoids deep recursion.
        let mut results = vec![(key, result)];
        while let Some((key, result)) = results.pop() {
            let finished = self.jobs.remove(&key).expect(LISTED);
            for waiter in finished.waiters {
                match waiter {
                    Waiter::Output { position } => {
                        self.finished.insert(position, result.clone());
                    }
                    Waiter::Job {
                        key,
                        request,
                        place,
                    } => {
                        let job = self.jobs.get_mut(&key).expect(LISTED);
                        job.receive(request, place, &result);
                        if job.missing > 0 {
                            continue;
                        }
                        let position = job.position;
                        match job.failure.take() {
                            Some(failure) => results.push((key, Err(failure.error))),
                            None => self.enqueue(key, position),
                        }
                    }
                }
            }
            if let Ok(frame) = result
                && key.node >= self.first_cached_node
            {
                self.cache.insert(key, frame);
            }
        }
    }
}

impl Job {
    /// Takes in one requested frame. Of several failures it keeps the one that
    /// was requested first, so that errors do not depend on timing.
    fn receive(&mut self, request: FrameRequest, place: usize, result: &Result<Frame>) {
        self.missing -= 1;
        match result {
            Ok(frame) => {
                let inputs = self.inputs.as_mut();
                let inputs = inputs.expect("a job that waits is not running");
                internals::insert(inputs, request, frame.clone());
            }
            Err(error) => {
                if self
                    .failure
                    .as_ref()
                    .is_none_or(|known| place < known.place)
                {
                    self.failure = Some(Failure {
                        place,
                        error: error.clone(),
                    });
                }
            }
        }
    }
}

/// Tells the caller of `next_frame` if a worker dies, so that it does not wait
/// forever.
struct LossNotice<'scheduler> {
    scheduler: &'scheduler Scheduler,
}

impl Drop for LossNotice<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        // If the lock is broken, the caller notices that instead.
        if let Ok(mut state) = self.scheduler.state.lock() {
            state.worker_lost = true;
        }
        self.scheduler.output_ready.notify_all();
    }
}

/// Tries the possible orders of events with loom:
/// `RUSTFLAGS="--cfg loom" cargo test --release -p revontulet-engine --lib`
#[cfg(all(test, loom))]
mod loom_tests;

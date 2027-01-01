//! Milestone 2: a graph of ten filters gives the same output with any number of
//! threads and without the cache, stays within its memory budget, and cleans
//! up after itself.

#![forbid(unsafe_code)]

use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::Duration;

use revontulet_api::CacheMode;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameShape;
use revontulet_api::Inputs;
use revontulet_api::PictureType;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::RenderSettings;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::Source;
use revontulet_api::SourceReader;
use revontulet_engine::Output;
use revontulet_testkit::first_difference;
use revontulet_testkit::generated_clip;
use revontulet_testkit::render_frame;

const FRAMES: usize = 40;

/// The filters of the test graph.
#[derive(Clone, Copy)]
enum Operation {
    /// Turns every sample upside down.
    Invert,
    /// Averages the frames up to this far away.
    TemporalAverage(usize),
    /// Plays backwards.
    Reverse,
    /// Averages two clips.
    Merge,
    /// Looks at frame `n` first, then asks for another one that depends on it.
    PickByContent,
    /// Mixes each row with the one above it.
    BlurDown,
    /// Marks every frame as an intra picture.
    MarkIntra,
}

struct TestFilter {
    output: ClipInfo,
    operation: Operation,
}

impl TestFilter {
    /// Which frame `PickByContent` wants after seeing `frame`.
    fn pick(frame: &Frame) -> Result<usize> {
        let mut sum = 0;
        for row in frame.rows::<u8>(0)? {
            sum += row.iter().map(|&sample| usize::from(sample)).sum::<usize>();
        }
        Ok(sum % FRAMES)
    }

    /// Averages frames with the properties of the first one.
    fn average(sources: &[&Frame], context: &RenderContext<'_>) -> Result<Frame> {
        let mut output = context.new_frame_like(sources[0]);
        for plane in 0..3 {
            let mut sources: Vec<_> = sources
                .iter()
                .map(|source| source.rows::<u8>(plane))
                .collect::<Result<_>>()?;
            for row in output.rows_mut::<u8>(plane)? {
                let rows: Vec<&[u8]> = sources
                    .iter_mut()
                    .map(|rows| rows.next().expect("all frames have the same size"))
                    .collect();
                for (x, sample) in row.iter_mut().enumerate() {
                    let sum: usize = rows.iter().map(|row| usize::from(row[x])).sum();
                    *sample = u8::try_from(sum / rows.len()).expect("an average of bytes");
                }
            }
        }
        Ok(output.finish())
    }
}

impl Filter for TestFilter {
    fn name(&self) -> &'static str {
        "test.operation"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        match self.operation {
            Operation::TemporalAverage(radius) => {
                let radius = isize::try_from(radius).expect("a small radius");
                for offset in -radius..=radius {
                    requests.frame_clamped(0, n, offset);
                }
            }
            Operation::Reverse => requests.frame(0, FRAMES - 1 - n),
            Operation::Merge => {
                requests.frame(0, n);
                requests.frame(1, n);
            }
            _ => requests.frame(0, n),
        }
    }

    fn request_more(&self, n: usize, ready: &Inputs, requests: &mut Requests) -> Result<()> {
        if let Operation::PickByContent = self.operation {
            requests.frame(0, Self::pick(ready.get(0, n)?)?);
        }
        Ok(())
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        match self.operation {
            Operation::Invert => {
                let mut output = inputs.get(0, n)?.to_mut()?;
                for plane in 0..3 {
                    for row in output.rows_mut::<u8>(plane)? {
                        for sample in row {
                            *sample = !*sample;
                        }
                    }
                }
                Ok(output.finish())
            }
            Operation::TemporalAverage(radius) => {
                let radius = isize::try_from(radius).expect("a small radius");
                let sources: Vec<&Frame> = (-radius..=radius)
                    .map(|offset| inputs.get_clamped(0, n, offset))
                    .collect::<Result<_>>()?;
                Self::average(&sources, context)
            }
            Operation::Reverse => inputs.get(0, FRAMES - 1 - n).cloned(),
            Operation::Merge => Self::average(&[inputs.get(0, n)?, inputs.get(1, n)?], context),
            Operation::PickByContent => {
                let current = inputs.get(0, n)?;
                let picked = inputs.get(0, Self::pick(current)?)?;
                Self::average(&[current, picked], context)
            }
            Operation::BlurDown => {
                let mut output = inputs.get(0, n)?.to_mut()?;
                for plane in 0..3 {
                    let mut above: Option<Vec<u8>> = None;
                    for row in output.rows_mut::<u8>(plane)? {
                        let original = row.to_vec();
                        for (sample, above) in row.iter_mut().zip(above.iter().flatten()) {
                            *sample = sample.midpoint(*above);
                        }
                        above = Some(original);
                    }
                }
                Ok(output.finish())
            }
            Operation::MarkIntra => {
                let mut output = inputs.get(0, n)?.to_mut()?;
                output.properties_mut().picture_type = Some(PictureType::Intra);
                Ok(output.finish())
            }
        }
    }
}

fn info(frame_count: usize) -> ClipInfo {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 48, 30);
    ClipInfo::try_new(shape, frame_count).expect("a valid clip")
}

fn apply(operation: Operation, inputs: &[&Clip]) -> Clip {
    let output = info(FRAMES);
    let inputs = inputs.iter().map(|&clip| clip.clone()).collect();
    Clip::from_filter(inputs, TestFilter { output, operation })
}

/// Ten filters. Some clips are read twice, once near and once far away.
fn ten_filters() -> Clip {
    let source = generated_clip(info(FRAMES));
    let inverted = apply(Operation::Invert, &[&source]);
    let smooth = apply(Operation::TemporalAverage(2), &[&source]);
    let reversed = apply(Operation::Reverse, &[&smooth]);
    let merged = apply(Operation::Merge, &[&inverted, &reversed]);
    let picked = apply(Operation::PickByContent, &[&merged]);
    let blurred = apply(Operation::BlurDown, &[&picked]);
    let mixed = apply(Operation::Merge, &[&blurred, &smooth]);
    let smoother = apply(Operation::TemporalAverage(1), &[&mixed]);
    apply(Operation::MarkIntra, &[&smoother])
}

fn settings(threads: usize, memory_budget: usize, cache: CacheMode) -> RenderSettings {
    let mut settings = RenderSettings::default();
    settings.threads = NonZeroUsize::new(threads);
    settings.memory_budget = memory_budget;
    settings.cache = cache;
    settings
}

fn all_threads() -> usize {
    std::thread::available_parallelism().map_or(4, NonZeroUsize::get)
}

fn assert_same(expected: &[Frame], output: Output, what: &str) {
    let mut count = 0;
    for (n, (expected, frame)) in expected.iter().zip(output).enumerate() {
        let frame = frame.expect("no filter fails");
        assert_eq!(
            first_difference(expected, &frame),
            None,
            "{what}, place {n}"
        );
        count += 1;
    }
    assert_eq!(count, expected.len(), "{what}: number of frames");
}

#[test]
fn threads_cache_and_budget_do_not_change_the_output() {
    let clip = ten_filters();
    let expected: Vec<Frame> = (0..FRAMES)
        .map(|n| render_frame(&clip, n).expect("no filter fails"))
        .collect();
    let generous = RenderSettings::default().memory_budget;
    for (what, settings) in [
        ("1 thread", settings(1, generous, CacheMode::On)),
        (
            "all threads",
            settings(all_threads(), generous, CacheMode::On),
        ),
        (
            "cache off",
            settings(all_threads(), generous, CacheMode::Off),
        ),
        ("no memory", settings(all_threads(), 0, CacheMode::On)),
        (
            "little memory",
            settings(all_threads(), 60_000, CacheMode::On),
        ),
    ] {
        let output = Output::start(&clip, (0..FRAMES).collect(), &settings);
        assert_same(&expected, output.expect("a valid graph"), what);
    }
    // Any order, with a frame asked for twice.
    let order = vec![39, 0, 7, 7, 38, 1, 20];
    let expected: Vec<Frame> = order.iter().map(|&n| expected[n].clone()).collect();
    let output = Output::start(&clip, order, &RenderSettings::default());
    assert_same(&expected, output.expect("a valid graph"), "random order");
}

#[test]
fn a_render_ends_with_no_live_frames() {
    let clip = ten_filters();
    let order: Vec<usize> = (0..FRAMES).collect();
    let mut output = Output::start(&clip, order, &RenderSettings::default()).expect("valid");
    let memory = Arc::clone(output.memory());
    let kept = output.next().expect("40 frames").expect("no filter fails");
    assert!(memory.peak() > 0, "frames are counted");
    // Cancels the other 39 frames.
    drop(output);
    let frame_bytes = info(1).shape().byte_count().expect("a small frame");
    assert_eq!(memory.live(), frame_bytes, "only the kept frame is left");
    drop(kept);
    assert_eq!(memory.live(), 0, "nothing is left");
}

/// Counts how many of its frames are being made at once.
struct Slow {
    output: ClipInfo,
    active: Arc<AtomicUsize>,
    most: Arc<AtomicUsize>,
}

impl Filter for Slow {
    fn name(&self) -> &'static str {
        "test.slow"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, _n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.most.fetch_max(active, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(5));
        self.active.fetch_sub(1, Ordering::SeqCst);
        Ok(context.new_frame().finish())
    }
}

/// Renders 24 slow frames on 8 threads. Returns the most frames that were made
/// at once and the peak memory, in frames.
fn render_slowly(budget_in_frames: usize) -> (usize, usize) {
    let output = info(24);
    let frame_bytes = output.shape().byte_count().expect("a small frame");
    let most = Arc::new(AtomicUsize::new(0));
    let filter = Slow {
        output,
        active: Arc::default(),
        most: Arc::clone(&most),
    };
    let clip = Clip::from_filter(Vec::new(), filter);
    let settings = settings(8, budget_in_frames * frame_bytes, CacheMode::On);
    let output = Output::start(&clip, (0..24).collect(), &settings).expect("a valid graph");
    let memory = Arc::clone(output.memory());
    for frame in output {
        frame.expect("no filter fails");
    }
    (most.load(Ordering::SeqCst), memory.peak() / frame_bytes)
}

#[test]
fn the_memory_budget_limits_how_many_frames_are_started() {
    assert_eq!(render_slowly(0).0, 1, "one frame is always allowed");
    let (most, peak) = render_slowly(3);
    assert!((2..=3).contains(&most), "{most} frames at once, budget 3");
    assert!(peak <= 3, "{peak} frames in memory, budget 3");
    assert!(render_slowly(1000).0 > 3, "a large budget uses the threads");
}

/// The output can be much smaller than what it is made of.
#[test]
fn large_frames_on_the_way_count_for_the_budget() {
    let large = info(24);
    let frame_bytes = large.shape().byte_count().expect("a small frame");
    let most = Arc::new(AtomicUsize::new(0));
    let slow = Slow {
        output: large,
        active: Arc::default(),
        most: Arc::clone(&most),
    };
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 1);
    let small = Gather {
        output: ClipInfo::try_new(shape, 24).expect("a valid clip"),
        before: 0,
        made: Arc::default(),
    };
    let clip = Clip::from_filter(vec![Clip::from_filter(Vec::new(), slow)], small);
    let settings = settings(8, 3 * frame_bytes, CacheMode::On);
    let output = Output::start(&clip, (0..24).collect(), &settings).expect("a valid graph");
    let memory = Arc::clone(output.memory());
    for frame in output {
        frame.expect("no filter fails");
    }
    let most = most.load(Ordering::SeqCst);
    assert!((1..=3).contains(&most), "{most} frames at once, budget 3");
    let peak = memory.peak().div_ceil(frame_bytes);
    assert!(peak <= 4, "{peak} frames in memory, budget 3");
}

/// Reads frame `n` and `before` more before it, and makes a frame of its own size.
struct Gather {
    output: ClipInfo,
    before: usize,
    /// How many frames it has made.
    made: Arc<AtomicUsize>,
}

impl Filter for Gather {
    fn name(&self) -> &'static str {
        "test.gather"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for frame in n.saturating_sub(self.before)..=n {
            requests.frame(0, frame);
        }
    }

    fn render(&self, _n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        self.made.fetch_add(1, Ordering::SeqCst);
        Ok(context.new_frame().finish())
    }
}

/// Large frames, of which small ones are made, and then a few numbers from 24 of those. Returns the
/// peak memory in large frames, and how many of them were made.
fn measure(order: Vec<usize>, settings: &RenderSettings) -> (usize, usize) {
    let gather = |input: Clip, info: ClipInfo, before| {
        let made = Arc::default();
        let filter = Gather {
            output: info,
            before,
            made: Arc::clone(&made),
        };
        (Clip::from_filter(vec![input], filter), made)
    };
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 8, 1);
    let numbers = ClipInfo::try_new(shape, 60).expect("a valid clip");
    let (large, made) = gather(generated_clip(numbers.clone()), info(60), 0);
    let (small, _) = gather(large.clone(), numbers.clone(), 0);
    let (all, _) = gather(small, numbers, 23);
    // It reads the large frame too, as filters do that use what was measured.
    let clip = Clip::from_filter(vec![all, large], TwoOfThem { output: info(60) });
    let output = Output::start(&clip, order, settings).expect("a valid graph");
    let memory = Arc::clone(output.memory());
    for frame in output {
        frame.expect("no filter fails");
    }
    let frame_bytes = info(1).shape().byte_count().expect("a small frame");
    (
        memory.peak().div_ceil(frame_bytes),
        made.load(Ordering::SeqCst),
    )
}

/// Hands on frame `n` of its second input, after both are ready.
struct TwoOfThem {
    output: ClipInfo,
}

impl Filter for TwoOfThem {
    fn name(&self) -> &'static str {
        "test.two"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        requests.frame(1, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        inputs.get(1, n).cloned()
    }
}

#[test]
fn frames_are_used_before_more_are_made() {
    let (peak, _) = measure(vec![50], &settings(1, 0, CacheMode::On));
    assert!(peak <= 4, "{peak} large frames at once");
}

#[test]
fn what_was_measured_is_kept_when_memory_is_short() {
    let frame_bytes = info(1).shape().byte_count().expect("a small frame");
    let settings = settings(1, 4 * frame_bytes, CacheMode::On);
    let (_, made) = measure((0..60).collect(), &settings);
    assert_eq!(made, 60, "each large frame is made once");
}

/// Fails or panics on frame 5.
struct Broken {
    output: ClipInfo,
    panics: bool,
}

impl Filter for Broken {
    fn name(&self) -> &'static str {
        "test.broken"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        match n {
            5 if self.panics => panic!("broken on purpose"),
            5 => Err(Error::from_plugin(std::io::Error::other("no model file"))),
            _ => inputs.get(0, n).cloned(),
        }
    }
}

fn broken(panics: bool) -> Clip {
    let output = info(FRAMES);
    let source = generated_clip(output.clone());
    let broken = Clip::from_filter(vec![source], Broken { output, panics });
    apply(Operation::Invert, &[&broken])
}

#[test]
fn an_error_comes_after_the_good_frames_and_ends_the_render() {
    let clip = broken(false);
    for _ in 0..2 {
        let order = (0..FRAMES).collect();
        let output = Output::start(&clip, order, &RenderSettings::default());
        let results: Vec<_> = output.expect("a valid graph").collect();
        assert_eq!(results.len(), 6, "five frames and an error");
        let error = results[5].as_ref().expect_err("frame 5 fails");
        assert_eq!(error.to_string(), "test.broken, frame 5: no model file");
    }
}

#[test]
fn after_a_panic_the_graph_cannot_be_used_again() {
    let clip = broken(true);
    let message = "test.broken, frame 5: the filter panicked: broken on purpose";
    let order: Vec<usize> = (0..FRAMES).collect();
    let output = Output::start(&clip, order.clone(), &RenderSettings::default());
    let last = output.expect("a valid graph").last().expect("some result");
    assert_eq!(last.expect_err("a panic").to_string(), message);
    let again = Output::start(&clip, order, &RenderSettings::default());
    assert_eq!(again.expect_err("a damaged graph").to_string(), message);
}

#[test]
fn a_frame_past_the_end_is_an_error() {
    let clip = generated_clip(info(3));
    let output = Output::start(&clip, vec![0, 3], &RenderSettings::default());
    assert!(
        matches!(output, Err(Error::OutOfRange { frame: 3, .. })),
        "{output:?}"
    );
}

/// Notes which frames are read, in order.
#[derive(Clone)]
struct Recorder {
    output: ClipInfo,
    reads: Arc<Mutex<Vec<usize>>>,
}

impl Source for Recorder {
    fn name(&self) -> &'static str {
        "test.recorder"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn open(&self) -> Result<Box<dyn SourceReader>> {
        Ok(Box::new(self.clone()))
    }
}

impl SourceReader for Recorder {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> Result<Frame> {
        self.reads.lock().expect("no test panics here").push(n);
        Ok(context.new_frame().finish())
    }
}

/// Ways to ask for frames, some of them slowly.
#[derive(Clone, Copy)]
enum Asking {
    /// For every second frame.
    Even,
    /// Input 0 is a clip made by `Even`, for this frame and the one before. Input 1
    /// is the source, for the odd frames.
    Woven,
}

/// Hands on the first frame that it asks for.
struct SlowToAsk {
    output: ClipInfo,
    asking: Asking,
}

impl Filter for SlowToAsk {
    fn name(&self) -> &'static str {
        "test.slow_to_ask"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        if n.is_multiple_of(3) {
            std::thread::sleep(Duration::from_millis(5));
        }
        match self.asking {
            Asking::Even => requests.frame(0, 2 * n),
            Asking::Woven => {
                requests.frame(0, n);
                requests.frame_clamped(0, n, -1);
                requests.frame(1, 2 * n + 1);
            }
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        let first = match self.asking {
            Asking::Even => 2 * n,
            Asking::Woven => n,
        };
        Ok(inputs.get(0, first)?.clone())
    }
}

/// Going back can cost a decoder hundreds of frames.
#[test]
fn a_source_is_read_in_order_although_filters_ask_out_of_order() {
    let ask = |asking, inputs: &[&Clip]| {
        let output = info(FRAMES);
        let inputs = inputs.iter().map(|&input| input.clone()).collect();
        Clip::from_filter(inputs, SlowToAsk { output, asking })
    };
    for asking in [Asking::Even, Asking::Woven] {
        let reads = Arc::default();
        let source = Clip::from_source(Recorder {
            output: info(2 * FRAMES),
            reads: Arc::clone(&reads),
        });
        let even = ask(Asking::Even, &[&source]);
        let (clip, step) = match asking {
            Asking::Even => (even, 2),
            Asking::Woven => (ask(Asking::Woven, &[&even, &source]), 1),
        };
        let settings = settings(8, usize::MAX, CacheMode::On);
        let frames = Output::start(&clip, (0..FRAMES).collect(), &settings);
        for frame in frames.expect("a valid graph") {
            frame.expect("no filter fails");
        }
        let expected: Vec<usize> = (0..2 * FRAMES).step_by(step).collect();
        assert_eq!(*reads.lock().expect("no test panics here"), expected);
    }
}

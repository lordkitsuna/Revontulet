//! Milestone 2: a graph of ten filters gives the same output with any number of
//! threads and without the cache, stays within its memory budget, and cleans
//! up after itself.

#![forbid(unsafe_code)]

use std::num::NonZeroUsize;
use std::sync::Arc;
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
                let mut output = inputs.get(0, n)?.to_mut();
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
                let mut output = inputs.get(0, n)?.to_mut();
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
                let mut output = inputs.get(0, n)?.to_mut();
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

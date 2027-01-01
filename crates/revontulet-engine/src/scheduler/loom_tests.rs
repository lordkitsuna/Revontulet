use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use revontulet_api::CacheMode;
use revontulet_api::ClipInfo;
use revontulet_api::Filter;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::SampleFormat;
use revontulet_api::Source;
use revontulet_api::SourceReader;

use super::*;
use crate::sync::Arc;
use crate::sync::thread;

/// A one-pixel clip whose value is the frame number.
struct Count {
    output: ClipInfo,
    /// Whether each frame is being made right now.
    active: [AtomicBool; 3],
    panics: bool,
}

/// Hands on the same frame.
struct Same {
    output: ClipInfo,
    /// What asking for frame 1 leads to.
    asking: Asking,
}

#[derive(Clone, Copy)]
enum Asking {
    Works,
    Fails,
    Panics,
}

impl Filter for Same {
    fn name(&self) -> &'static str {
        "same"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        match self.asking {
            // There are three frames.
            Asking::Fails if n == 1 => requests.frame(0, 3),
            // Panics without printing a message each time.
            Asking::Panics if n == 1 => std::panic::resume_unwind(Box::new("broken")),
            _ => requests.frame(0, n),
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(0, n)?.clone())
    }
}

/// Adds the frame before, and asks for the first frame late.
struct Add {
    output: ClipInfo,
}

impl Filter for Count {
    fn name(&self) -> &'static str {
        "count"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        if self.panics && n == 1 {
            // Panics without printing a message each time.
            std::panic::resume_unwind(Box::new("broken"));
        }
        let was_active = self.active[n].swap(true, Ordering::SeqCst);
        assert!(!was_active, "frame {n} is made twice at the same time");
        // Lets the other threads run in the middle of this.
        thread::yield_now();
        let mut frame = context.new_frame();
        for row in frame.rows_mut::<u8>(0)? {
            row.fill(u8::try_from(n).expect("few frames"));
        }
        self.active[n].store(false, Ordering::SeqCst);
        Ok(frame.finish())
    }
}

/// The same frames as `Count`, from a source.
struct CountSource {
    output: ClipInfo,
    only_rises: bool,
}

struct CountReader {
    /// The lowest frame that a decoder could go on with.
    next: usize,
    /// Fails if a frame comes after a later one.
    only_rises: bool,
}

impl Source for CountSource {
    fn name(&self) -> &'static str {
        "count source"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn open(&self) -> Result<Box<dyn SourceReader>> {
        Ok(Box::new(CountReader {
            next: 0,
            only_rises: self.only_rises,
        }))
    }
}

impl SourceReader for CountReader {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> Result<Frame> {
        assert!(!self.only_rises || n >= self.next, "it went back to {n}");
        self.next = n + 1;
        let mut frame = context.new_frame();
        for row in frame.rows_mut::<u8>(0)? {
            row.fill(u8::try_from(n).expect("few frames"));
        }
        Ok(frame.finish())
    }
}

impl Filter for Add {
    fn name(&self) -> &'static str {
        "add"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn request_more(&self, n: usize, _ready: &Inputs, requests: &mut Requests) -> Result<()> {
        requests.frame_clamped(0, n, -1);
        Ok(())
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let sum = value(inputs.get(0, n)?) + value(inputs.get_clamped(0, n, -1)?);
        let mut frame = context.new_frame();
        for row in frame.rows_mut::<u8>(0)? {
            row.fill(sum);
        }
        Ok(frame.finish())
    }
}

fn value(frame: &Frame) -> u8 {
    let mut rows = frame.rows::<u8>(0).expect("an 8-bit frame");
    rows.next().expect("one row")[0]
}

fn clip(panics: bool) -> Clip {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 1, 1);
    let output = ClipInfo::try_new(shape, 3).expect("a valid clip");
    let count = Count {
        output: output.clone(),
        active: Default::default(),
        panics,
    };
    Clip::from_filter(vec![Clip::from_filter(Vec::new(), count)], Add { output })
}

fn source_clip() -> Clip {
    let output = clip(false).info().clone();
    let source = CountSource {
        output: output.clone(),
        only_rises: false,
    };
    Clip::from_filter(vec![Clip::from_source(source)], Add { output })
}

fn rising_source_clip(asking: Asking) -> Clip {
    let output = clip(false).info().clone();
    let source = CountSource {
        output: output.clone(),
        only_rises: true,
    };
    let inputs = vec![Clip::from_source(source)];
    Clip::from_filter(inputs, Same { output, asking })
}

/// Runs `consume` beside `workers` workers, in every order loom finds with up
/// to two forced thread switches. A deadlock fails the test. Afterwards no
/// frame may be left.
fn explore(
    clip: fn() -> Clip,
    order: &'static [usize],
    workers: usize,
    settings: RenderSettings,
    consume: fn(&Scheduler),
) {
    let mut model = loom::model::Builder::new();
    model.preemption_bound = Some(2);
    model.max_branches = 10_000;
    model.check(move || {
        let scheduler = Scheduler::try_new(&clip(), order.to_vec(), workers, &settings);
        let scheduler = Arc::new(scheduler.expect("a valid graph"));
        let mut threads: Vec<_> = (0..workers)
            .map(|_| {
                let scheduler = Arc::clone(&scheduler);
                thread::spawn(move || scheduler.work())
            })
            .collect();
        for source in 0..scheduler.source_count() {
            let scheduler = Arc::clone(&scheduler);
            threads.push(thread::spawn(move || scheduler.serve(source)));
        }
        consume(&scheduler);
        scheduler.stop();
        for thread in threads {
            thread.join().expect("no worker panics");
        }
        assert_eq!(scheduler.memory().live(), 0, "every frame is freed");
    });
}

fn expect_all(scheduler: &Scheduler) {
    for expected in [1, 3] {
        let frame = scheduler.next_frame().expect("two frames");
        assert_eq!(value(&frame.expect("no filter fails")), expected);
    }
    assert!(scheduler.next_frame().is_none(), "only two frames");
}

#[test]
fn two_workers_share_jobs() {
    explore(
        || clip(false),
        &[1, 2],
        2,
        RenderSettings::default(),
        expect_all,
    );
}

#[test]
fn a_tiny_budget_without_cache_still_finishes() {
    let mut settings = RenderSettings::default();
    settings.memory_budget = 0;
    settings.cache = CacheMode::Off;
    explore(|| clip(false), &[1, 2], 2, settings, expect_all);
}

#[test]
fn stopping_early_ends_every_worker() {
    explore(
        || clip(false),
        &[1, 2],
        2,
        RenderSettings::default(),
        |scheduler| {
            let frame = scheduler.next_frame().expect("two frames");
            assert_eq!(value(&frame.expect("no filter fails")), 1);
        },
    );
}

#[test]
fn stopping_at_once_ends_every_worker() {
    explore(
        || clip(false),
        &[1, 2],
        2,
        RenderSettings::default(),
        |_| {},
    );
}

#[test]
fn a_panic_ends_the_render() {
    explore(
        || clip(true),
        &[1, 2],
        2,
        RenderSettings::default(),
        |scheduler| {
            let result = scheduler.next_frame().expect("an error comes first");
            assert!(
                matches!(
                    &result,
                    Err(Error::InFilter {
                        filter,
                        frame: 1,
                        ..
                    }) if filter == "count"
                ),
                "{result:?}"
            );
            assert!(scheduler.next_frame().is_none(), "nothing follows an error");
        },
    );
}

#[test]
fn a_source_serves_a_worker() {
    explore(
        source_clip,
        &[1, 2],
        1,
        RenderSettings::default(),
        expect_all,
    );
}

#[test]
fn stopping_early_ends_a_source() {
    explore(
        source_clip,
        &[1, 2],
        1,
        RenderSettings::default(),
        |scheduler| {
            let frame = scheduler.next_frame().expect("two frames");
            assert_eq!(value(&frame.expect("no filter fails")), 1);
        },
    );
}

#[test]
fn a_source_never_goes_back_for_a_slow_request() {
    explore(
        || rising_source_clip(Asking::Works),
        &[1, 2],
        2,
        RenderSettings::default(),
        |scheduler| {
            for expected in [1, 2] {
                let frame = scheduler.next_frame().expect("two frames");
                assert_eq!(value(&frame.expect("the source only rises")), expected);
            }
        },
    );
}

#[test]
fn stopping_ends_a_source_that_waits_for_a_request() {
    explore(
        || rising_source_clip(Asking::Works),
        &[1, 2],
        2,
        RenderSettings::default(),
        |_| {},
    );
}

#[test]
fn a_failed_request_does_not_hold_up_a_source() {
    explore(
        || rising_source_clip(Asking::Fails),
        &[1, 2],
        2,
        RenderSettings::default(),
        expect_one_error,
    );
}

#[test]
fn a_panic_in_a_request_does_not_hold_up_a_source() {
    explore(
        || rising_source_clip(Asking::Panics),
        &[1, 2],
        2,
        RenderSettings::default(),
        expect_one_error,
    );
}

fn expect_one_error(scheduler: &Scheduler) {
    let result = scheduler.next_frame().expect("an error comes first");
    assert!(
        matches!(&result, Err(Error::InFilter { frame: 1, .. })),
        "{result:?}"
    );
    assert!(scheduler.next_frame().is_none(), "nothing follows an error");
}

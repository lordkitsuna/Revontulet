//! Filters on the GPU: they mix with filters on the CPU, work in every format,
//! and wrong work is an error. Skipped without a GPU, unless
//! `REVONTULET_REQUIRE_GPU` is set.

#![forbid(unsafe_code)]

use std::num::NonZeroUsize;
use std::sync::Arc;

use revontulet_api::CacheMode;
use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuUse;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PictureType;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::RenderSettings;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;
use revontulet_engine::Output;

const FRAMES: usize = 30;

/// What the CPU adds to every sample in place of the work of `Plan`.
const ON_CPU: f32 = 99.0;

type Plan = fn(&GpuInputs<'_>, usize) -> Result<GpuWork>;

/// Each sample plus the one three to the right and one below, halved. Edges
/// repeat.
struct Smear {
    output: ClipInfo,
    /// Whether it offers its GPU version.
    has_gpu: bool,
    shader: GpuShader,
    weights: Arc<[f32]>,
}

impl Smear {
    fn apply(clip: &Clip, has_gpu: bool) -> Clip {
        let text = "
            fn pixel(at: vec2<i32>) -> f32 {
                let near = source(at) * weights(0) + source(at + vec2(3, 1)) * weights(7);
                return select(near, floor(near), rounds_down() > 0.0);
            }";
        let filter = Self {
            output: clip.info().clone(),
            has_gpu,
            shader: GpuShader::new(text)
                .source("source")
                .number("rounds_down")
                .table("weights"),
            weights: Arc::from([0.5, 0.5]),
        };
        Clip::from_filter(vec![clip.clone()], filter)
    }

    fn smear<T: Sample + Into<f32>>(
        &self,
        from: &Frame,
        context: &RenderContext<'_>,
        to_sample: fn(f32) -> T,
    ) -> Result<Frame> {
        let mut output = context.new_frame_like(from);
        for plane in 0..self.output.plane_count() {
            let from: Vec<&[T]> = from.rows::<T>(plane)?.collect();
            for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
                let below = from[(y + 1).min(from.len() - 1)];
                for (x, to) in to.iter_mut().enumerate() {
                    let near: f32 = from[y][x].into();
                    let far: f32 = below[(x + 3).min(below.len() - 1)].into();
                    *to = to_sample(near * 0.5 + far * 0.5);
                }
            }
        }
        Ok(output.finish())
    }
}

impl Filter for Smear {
    fn name(&self) -> &'static str {
        "test.smear"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let from = inputs.get(0, n)?;
        match self.output.sample {
            SampleFormat::U8 => self.smear::<u8>(from, context, |value| value as u8),
            SampleFormat::F32 => self.smear::<f32>(from, context, |value| value),
            _ => self.smear::<u16>(from, context, |value| value as u16),
        }
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        self.has_gpu.then_some(self)
    }
}

impl GpuFilter for Smear {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let from = inputs.get(0, n)?;
        let mut work = GpuWork::new(from.properties().clone());
        let is_float = self.output.sample == SampleFormat::F32;
        for plane in 0..self.output.plane_count() {
            work.run(
                GpuPass::new(&self.shader, &GpuWork::output(plane))
                    .read(&from.plane(plane))
                    .number(if is_float { 0.0 } else { 1.0 })
                    .table(&self.weights),
            );
        }
        Ok(work)
    }
}

/// Runs any plan on the GPU. On the CPU it makes frames of `ON_CPU`.
struct Planned<P> {
    output: ClipInfo,
    plan: P,
}

impl<P> Filter for Planned<P>
where
    P: Fn(&GpuInputs<'_>, usize) -> Result<GpuWork> + Send + Sync + 'static,
{
    fn name(&self) -> &'static str {
        "test.planned"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, _n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut output = context.new_frame();
        for row in output.rows_mut::<f32>(0)? {
            row.fill(ON_CPU);
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl<P> GpuFilter for Planned<P>
where
    P: Fn(&GpuInputs<'_>, usize) -> Result<GpuWork> + Send + Sync + 'static,
{
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        (self.plan)(inputs, n)
    }
}

fn painted(sample: SampleFormat, layout: PlaneLayout, width: usize, height: usize) -> Clip {
    let shape = FrameShape::new(sample, layout, width, height);
    let info = ClipInfo::try_new(shape, FRAMES).expect("a valid clip");
    let max = sample.max_value().map_or(1.0, f32::from);
    revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
        let mixed = at.frame * 31 + at.plane * 57 + at.y * 13 + at.x * at.x * 7;
        ((mixed % 256) as f32 / 255.0 * max).floor()
    })
}

/// Renders `clip` with `plan` on the GPU. `None` if there is no GPU.
fn first_planned<P>(plan: P, gpu: GpuUse) -> Option<Result<Frame>>
where
    P: Fn(&GpuInputs<'_>, usize) -> Result<GpuWork> + Send + Sync + 'static,
{
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let filter = Planned {
        output: clip.info().clone(),
        plan,
    };
    let clip = Clip::from_filter(vec![clip], filter);
    let mut settings = RenderSettings::default();
    settings.gpu = gpu;
    match Output::start(&clip, vec![1], &settings) {
        // `check_gpu` complains if there should be one.
        Err(Error::Gpu { .. }) => None,
        output => output.expect("the graph is valid").next(),
    }
}

fn samples(frame: &Frame) -> Vec<f32> {
    let rows = frame.rows::<f32>(0).expect("a plane of floats");
    rows.flatten().copied().collect()
}

#[test]
fn every_format_and_odd_sizes_work() {
    for sample in [
        SampleFormat::U8,
        SampleFormat::U10,
        SampleFormat::U12,
        SampleFormat::U16,
        SampleFormat::F32,
    ] {
        for layout in [PlaneLayout::Grey, PlaneLayout::Yuv420, PlaneLayout::Rgb] {
            for (width, height) in [(1, 1), (33, 17), (70, 9)] {
                let clip = Smear::apply(&painted(sample, layout, width, height), true);
                revontulet_testkit::check_gpu(&clip, 0.0);
            }
        }
    }
}

/// Frames go back and forth, and some are needed in both places.
#[test]
fn filters_on_both_sides_mix() {
    let source = painted(SampleFormat::U8, PlaneLayout::Yuv420, 64, 36);
    let mut clip = source;
    for has_gpu in [true, false, true, true, false, false, true] {
        let smeared = Smear::apply(&clip, has_gpu);
        clip = revontulet_testkit::blend_previous(Smear::apply(&smeared, !has_gpu));
    }
    revontulet_testkit::check_gpu(&clip, 0.0);

    let expected: Vec<Frame> = [7, 3, 3, 29, 0]
        .iter()
        .map(|&n| revontulet_testkit::render_frame(&clip, n).expect("no filter fails"))
        .collect();
    for (threads, budget, cache) in [
        (1, usize::MAX, CacheMode::On),
        (8, 0, CacheMode::On),
        (8, usize::MAX, CacheMode::Off),
    ] {
        let mut settings = RenderSettings::default();
        settings.threads = NonZeroUsize::new(threads);
        settings.gpu_memory_budget = budget;
        settings.cache = cache;
        let output = Output::start(&clip, vec![7, 3, 3, 29, 0], &settings).expect("a valid graph");
        let found: Vec<Frame> = output
            .map(|frame| frame.expect("no filter fails"))
            .collect();
        assert_eq!(found.len(), expected.len());
        for (found, expected) in found.iter().zip(&expected) {
            assert_eq!(revontulet_testkit::first_difference(found, expected), None);
        }
    }
}

#[test]
fn a_render_leaves_nothing_on_the_gpu() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, 256, 16);
    let clip = Smear::apply(&Smear::apply(&clip, true), true);
    let mut settings = RenderSettings::default();
    settings.threads = NonZeroUsize::new(4);
    // One frame of the output, which then takes one more for its input.
    settings.gpu_memory_budget = 256 * 16;
    let output = Output::start(&clip, (0..FRAMES).collect(), &settings).expect("a valid graph");
    let Some(memory) = output.gpu_memory().map(Arc::clone) else {
        return;
    };
    let frames: Vec<Frame> = output
        .map(|frame| frame.expect("no filter fails"))
        .collect();
    assert_eq!(frames.len(), FRAMES);
    assert!(memory.peak() > 0, "frames are counted");
    // Also while the caller keeps the frames, which are in main memory.
    assert_eq!(memory.live(), 0, "nothing is left");
    drop(frames);
}

#[test]
fn the_same_frame_needs_no_work() {
    let plan: Plan = |inputs, n| {
        let frame = inputs.get(0, n)?;
        let mut properties = frame.properties().clone();
        properties.picture_type = Some(PictureType::Intra);
        Ok(GpuWork::same(&frame, properties))
    };
    let Some(frame) = first_planned(plan, GpuUse::Required) else {
        return;
    };
    let frame = frame.expect("the plan is sound");
    let source = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let source = revontulet_testkit::render_frame(&source, 1).expect("no filter fails");
    assert_eq!(samples(&frame), samples(&source));
    assert_eq!(frame.properties().picture_type, Some(PictureType::Intra));
}

#[test]
fn passes_see_what_earlier_ones_wrote() {
    let plan: Plan = |inputs, n| {
        let frame = inputs.get(0, n)?;
        let mut work = GpuWork::new(FrameProperties::default());
        let mut picture = work.vector_scratch(9, 7);
        let start = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(vec2<f32>(at), 1.0, 0.0); }",
        );
        work.run(GpuPass::new(&start, &picture));
        let step = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> vec4<f32> {
                return before(at) + vec4(0.0, 0.0, 1.0, f32(before_size().x));
            }",
        )
        .vector_source("before");
        for _ in 0..10 {
            let next = work.vector_scratch(9, 7);
            work.run(GpuPass::new(&step, &next).read(&picture));
            picture = next;
        }
        let end = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> f32 {
                let last = made(at + 100);
                return last.x * 1000.0 + last.y * 100.0 + last.z + last.w
                    + 0.0 * source(at) + f32(target_size().y);
            }",
        )
        .vector_source("made")
        .source("source");
        work.run(
            GpuPass::new(&end, &GpuWork::output(0))
                .read(&picture)
                .read(&frame.plane(0)),
        );
        Ok(work)
    };
    let Some(frame) = first_planned(plan, GpuUse::Required) else {
        return;
    };
    let expected = 8.0 * 1000.0 + 6.0 * 100.0 + 11.0 + 90.0 + 3.0;
    assert_eq!(samples(&frame.expect("the plan is sound")), [expected; 15]);
}

/// A pass that says it takes long is run in parts, which must not show. The samples are of each
/// kind that a picture can have, and the last part has fewer rows than the others.
#[test]
fn long_passes_are_whole() {
    const TEXT: &str = "fn pixel(at: vec2<i32>) -> f32 {
        return offset() + list(at.y) + f32((at.x * 7 + at.y * 31 + i32(source(at))) % 200);
    }";
    let plan: Plan = |inputs, n| {
        let list: Arc<[f32]> = (0..43).map(|number| (number % 5) as f32).collect();
        let source = inputs.get(0, n)?.plane(0);
        let mut work = GpuWork::new(FrameProperties::default());
        let shader = GpuShader::new(TEXT).source("source");
        let shader = shader.number("offset").table("list");
        let pass = |target: &GpuPicture, reads| {
            let pass = GpuPass::new(&shader, target).read(&source).number(3.0);
            pass.table(&list).reads_per_sample(reads)
        };
        let [light, heavy] = [1, usize::MAX].map(|reads| {
            let picture = work.scratch(51, 43);
            work.run(pass(&picture, reads));
            picture
        });
        let vectors = work.vector_scratch(51, 43);
        let text = "fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(heavy(at)); }";
        let shader = GpuShader::new(text).source("heavy");
        work.run(
            GpuPass::new(&shader, &vectors)
                .read(&heavy)
                .reads_per_sample(usize::MAX),
        );
        // How many samples differ, and how many are not 0.
        let text = "fn pixel(at: vec2<i32>) -> f32 {
            var count = 0;
            for (var y = 0; y < 43; y++) {
                for (var x = 0; x < 51; x++) {
                    let all = vec4(light(vec2(x, y)));
                    if at.y > 0 {
                        count += i32(all.x >= 3.0);
                    } else if any(vectors(vec2(x, y)) != all) {
                        count++;
                    }
                }
            }
            return f32(count);
        }";
        let shader = GpuShader::new(text).source("light");
        let shader = shader.vector_source("vectors");
        let pass = GpuPass::new(&shader, &GpuWork::output(0)).read(&light);
        work.run(pass.read(&vectors));
        Ok(work)
    };
    let Some(frame) = first_planned(plan, GpuUse::Required) else {
        return;
    };
    let found = samples(&frame.expect("the plan is sound"));
    assert_eq!(found[..5], [0.0; 5], "samples that differ");
    assert_eq!(found[5..], [51.0 * 43.0; 10], "samples that were made");
}

/// Samples that are made in blocks are those that `pixel` makes one by one, also where blocks reach
/// beyond the picture, where the pass runs in parts, and where a GPU cannot count all workgroups.
#[test]
fn blocks_are_whole() {
    let cases = [
        ([51, 43], [1, 1], 1),
        ([51, 43], [4, 2], 1),
        ([51, 43], [3, 5], usize::MAX),
        ([51, 43], [1, 16], 1),
        ([51, 43], [16, 1], usize::MAX),
        ([1, 1], [4, 4], 1),
        ([33, 2], [2, 3], usize::MAX),
        ([2, 70_001], [1, 1], 1),
    ];
    for (size, block, reads) in cases {
        for is_vector in [false, true] {
            let plan = move |_: &GpuInputs<'_>, _| Ok(in_blocks(size, block, reads, is_vector));
            let Some(frame) = first_planned(plan, GpuUse::Required) else {
                return;
            };
            let found = samples(&frame.expect("the plan is sound"));
            let what = format!("{size:?} in {block:?}, vectors: {is_vector}");
            assert_eq!(found[..5], [0.0; 5], "samples that differ, {what}");
            let all = (size[0] * size[1]) as f32;
            assert_eq!(found[5..], [all; 10], "samples that were made, {what}");
        }
    }
}

/// Makes a picture sample by sample, and again in blocks. Of the output, the first row has how many
/// samples differ, and the others how many are not 0.
fn in_blocks(size: [usize; 2], block: [usize; 2], reads: usize, is_vector: bool) -> GpuWork {
    let mut work = GpuWork::new(FrameProperties::default());
    let kind = if is_vector { "vec4<f32>" } else { "f32" };
    let sample = format!(
        "fn sample(at: vec2<i32>) -> {kind} {{
            return f32(1 + at.x + at.y * 64) * {kind}({});
        }}\n",
        if is_vector {
            "1.0, 2.0, 3.0, 4.0"
        } else {
            "1.0"
        },
    );
    let [width, height] = block;
    let places = (0..height).flat_map(|y| (0..width).map(move |x| [x, y]));
    let made: Vec<_> = places
        .map(|[x, y]| format!("sample(at + vec2({x}, {y}))"))
        .collect();
    let one = format!("{sample}fn pixel(at: vec2<i32>) -> {kind} {{ return sample(at); }}");
    let many = format!(
        "{sample}fn pixels(at: vec2<i32>) -> array<{kind}, {}> {{
            // A block begins at a multiple of its size.
            let is_aligned = f32(all(at % vec2({width}, {height}) == vec2(0)));
            var made = array({});
            made[0] *= is_aligned;
            return made;
        }}",
        made.len(),
        made.join(", "),
    );
    let shaders = [
        GpuShader::new(one),
        GpuShader::new(many).block(width, height),
    ];
    let pictures = shaders.map(|shader| {
        let [width, height] = size;
        let picture = if is_vector {
            work.vector_scratch(width, height)
        } else {
            work.scratch(width, height)
        };
        work.run(GpuPass::new(&shader, &picture).reads_per_sample(reads));
        picture
    });
    let text = "fn pixel(at: vec2<i32>) -> f32 {
        var count = 0;
        for (var y = 0; y < one_size().y; y++) {
            for (var x = 0; x < one_size().x; x++) {
                let made = vec4(many(vec2(x, y)));
                if at.y > 0 {
                    count += i32(all(made > vec4(0.0)));
                } else {
                    count += i32(any(made != vec4(one(vec2(x, y)))));
                }
            }
        }
        return f32(count);
    }";
    // A vector cannot be made of one.
    let (mut text, mut shader) = (text.to_owned(), None);
    if is_vector {
        text = text.replace("vec4(many(vec2(x, y)))", "many(vec2(x, y))");
        text = text.replace("vec4(one(vec2(x, y)))", "one(vec2(x, y))");
        let new = GpuShader::new(&*text).vector_source("one");
        shader = Some(new.vector_source("many"));
    }
    let shader = shader.unwrap_or_else(|| GpuShader::new(text).source("one").source("many"));
    let pass = GpuPass::new(&shader, &GpuWork::output(0));
    work.run(
        pictures
            .iter()
            .fold(pass, |pass, picture| pass.read(picture)),
    );
    work
}

/// A matrix has four samples next to each other. Beyond the edges the last one repeats.
#[test]
fn pictures_can_be_read_by_the_matrix() {
    let plan: Plan = |_, _| {
        let mut work = GpuWork::new(FrameProperties::default());
        let picture = work.vector_scratch(8, 3);
        let text = "fn pixel(at: vec2<i32>) -> vec4<f32> {
            return vec4(0.0, 1.0, 2.0, 3.0) + f32(4 * at.x + 100 * at.y);
        }";
        work.run(GpuPass::new(&GpuShader::new(text), &picture));
        let text = "fn pixel(at: vec2<i32>) -> f32 {
            if at.y == 2 {
                return f32(numbers_size().x * 10 + numbers_size().y);
            }
            // The matrices -1 to 3 of rows 1 and 9.
            let matrix = numbers(vec2(at.x - 1, 1 + 8 * at.y));
            return matrix[2][1] + 1000.0 * f32(all(matrix[3] == vectors(vec2(7, 1 + at.y))));
        }";
        let shader = GpuShader::new(text).matrix_source("numbers");
        let shader = shader.vector_source("vectors");
        let pass = GpuPass::new(&shader, &GpuWork::output(0));
        work.run(pass.read(&picture).read(&picture));
        Ok(work)
    };
    let Some(frame) = first_planned(plan, GpuUse::Required) else {
        return;
    };
    let found = samples(&frame.expect("the plan is sound"));
    let expected = [
        [109.0, 109.0, 1125.0, 1125.0, 1125.0],
        [209.0, 209.0, 1225.0, 1225.0, 1225.0],
        [23.0; 5],
    ];
    assert_eq!(found, expected.concat());
}

/// Frames of whole numbers have several samples to a word.
#[test]
fn long_passes_make_whole_frames() {
    for (sample, tolerance) in [(SampleFormat::U8, 0.0), (SampleFormat::U10, 0.0)] {
        let info = ClipInfo::try_new(FrameShape::new(sample, PlaneLayout::Yuv420, 50, 46), 2);
        let clip = revontulet_testkit::generated_clip(info.expect("a valid clip"));
        let heavy = Clip::from_filter(vec![clip.clone()], HeavyCopy(clip.info().clone()));
        revontulet_testkit::check_gpu(&heavy, tolerance);
    }
}

fn copy() -> GpuShader {
    GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return source(at); }").source("source")
}

/// Changes nothing, and says that it takes long.
struct HeavyCopy(ClipInfo);

impl Filter for HeavyCopy {
    fn name(&self) -> &'static str {
        "test.heavy_copy"
    }

    fn output(&self) -> &ClipInfo {
        &self.0
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn render(&self, n: usize, inputs: &Inputs, _: &RenderContext<'_>) -> Result<Frame> {
        Ok(inputs.get(0, n)?.clone())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for HeavyCopy {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let frame = inputs.get(0, n)?;
        let mut work = GpuWork::new(frame.properties().clone());
        for plane in 0..3 {
            let pass = GpuPass::new(&copy(), &GpuWork::output(plane)).read(&frame.plane(plane));
            work.run(pass.reads_per_sample(usize::MAX));
        }
        Ok(work)
    }
}

/// The side of the pictures between passes.
const SIDE: usize = 1024;

/// So many samples that a frame takes more than one submission, and frames
/// share the memory between passes: each has to get its own samples back.
#[test]
fn long_work_of_many_frames_does_not_mix() {
    let plan: Plan = |inputs, n| {
        let from = inputs.get(0, n)?;
        let mut work = GpuWork::new(FrameProperties::default());
        let pictures = [
            work.vector_scratch(SIDE, SIDE),
            work.vector_scratch(SIDE, SIDE),
        ];
        let start = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(source(at % vec2(5, 3))); }",
        )
        .source("source");
        work.run(GpuPass::new(&start, &pictures[0]).read(&from.plane(0)));
        let step = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> vec4<f32> { return before(at) + vec4(1.0); }",
        )
        .vector_source("before");
        for number in 0..STEPS {
            let (from, to) = (&pictures[number % 2], &pictures[(number + 1) % 2]);
            work.run(GpuPass::new(&step, to).read(from));
        }
        let end = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> f32 { return made(at + vec2(1000, 1020)).w; }",
        )
        .vector_source("made");
        work.run(GpuPass::new(&end, &GpuWork::output(0)).read(&pictures[0]));
        Ok(work)
    };
    check_long_work(plan, 2);
}

/// Every step has a picture of its own, but the memory goes from one to another. The first
/// picture is needed until the end.
#[test]
fn pictures_share_memory_once_they_are_not_needed() {
    let plan: Plan = |inputs, n| {
        let from = inputs.get(0, n)?;
        let mut work = GpuWork::new(FrameProperties::default());
        let start = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(source(at % vec2(5, 3))); }",
        )
        .source("source");
        let first = work.vector_scratch(SIDE, SIDE);
        work.run(GpuPass::new(&start, &first).read(&from.plane(0)));
        let step = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> vec4<f32> { return before(at) + vec4(1.0); }",
        )
        .vector_source("before");
        let mut picture = first.clone();
        for _ in 0..STEPS {
            let next = work.vector_scratch(SIDE, SIDE);
            work.run(GpuPass::new(&step, &next).read(&picture));
            picture = next;
        }
        let end = GpuShader::new(
            "fn pixel(at: vec2<i32>) -> f32 {
                let place = at + vec2(1000, 1020);
                return made(place).w + first(place).x - first(at).x;
            }",
        )
        .vector_source("made")
        .vector_source("first");
        let end = GpuPass::new(&end, &GpuWork::output(0));
        work.run(end.read(&picture).read(&first));
        Ok(work)
    };
    check_long_work(plan, 3);
}

/// Two pictures are needed at once, and memory for the larger one also fits the smaller one. The
/// order in which it comes back must not matter for the next frame.
#[test]
fn every_picture_gets_the_memory_that_fits_best() {
    let plan: Plan = |_, _| {
        let mut work = GpuWork::new(FrameProperties::default());
        let small = work.scratch(SIDE, 1000);
        let large = work.scratch(SIDE, 1200);
        let tiny = work.scratch(8, 8);
        let start = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return f32(at.x); }");
        for picture in [&small, &large] {
            work.run(GpuPass::new(&start, picture));
        }
        let copy = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return source(at); }");
        let copy = copy.source("source");
        work.run(GpuPass::new(&copy, &tiny).read(&large));
        let sum = "fn pixel(at: vec2<i32>) -> f32 { return one(at) + other(at); }";
        let sum = GpuShader::new(sum).source("one").source("other");
        let end = GpuPass::new(&sum, &GpuWork::output(0));
        work.run(end.read(&small).read(&tiny));
        Ok(work)
    };
    let source = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let filter = Planned {
        output: source.info().clone(),
        plan,
    };
    let clip = Clip::from_filter(vec![source], filter);
    let settings = RenderSettings::default();
    let output = Output::start(&clip, (0..12).collect(), &settings).expect("a valid graph");
    let Some(memory) = output.gpu_memory().map(Arc::clone) else {
        return;
    };
    for frame in output {
        let made = samples(&frame.expect("the plan is sound"));
        assert_eq!(made[..5], [0.0, 2.0, 4.0, 6.0, 8.0]);
    }
    let needed = SIDE * (1000 + 1200) * 4;
    let peak = memory.peak();
    assert!(peak < needed + needed / 5, "{peak} instead of {needed}");
}

/// Pictures get smaller from step to step. All that come after the first two fit into their memory.
#[test]
fn small_pictures_share_the_memory_of_a_large_one() {
    let plan: Plan = |inputs, n| {
        let from = inputs.get(0, n)?;
        let mut work = GpuWork::new(FrameProperties::default());
        let copy = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return source(at); }");
        let copy = copy.source("source");
        let mut made = vec![from.plane(0)];
        for step in 0..6 {
            let next = work.scratch(SIDE, SIDE >> step);
            work.run(GpuPass::new(&copy, &next).read(&made[step]));
            made.push(next);
        }
        let sum = "fn pixel(at: vec2<i32>) -> f32 { return a(at) + b(at) + c(at); }";
        let sum = GpuShader::new(sum).source("a").source("b").source("c");
        let end = GpuPass::new(&sum, &GpuWork::output(0));
        work.run(end.read(&made[3]).read(&made[4]).read(&made[6]));
        Ok(work)
    };
    let source = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let filter = Planned {
        output: source.info().clone(),
        plan,
    };
    let clip = Clip::from_filter(vec![source.clone()], filter);
    let settings = RenderSettings::default();
    let output = Output::start(&clip, (0..8).collect(), &settings).expect("a valid graph");
    let Some(memory) = output.gpu_memory().map(Arc::clone) else {
        return;
    };
    for (n, frame) in output.enumerate() {
        let expected = revontulet_testkit::render_frame(&source, n).expect("no filter fails");
        let expected: Vec<f32> = samples(&expected)
            .iter()
            .map(|sample| 3.0 * sample)
            .collect();
        assert_eq!(samples(&frame.expect("the plan is sound")), expected, "{n}");
    }
    let needed = SIDE * (SIDE + SIDE / 2) * 4;
    let peak = memory.peak();
    assert!(peak < needed + needed / 5, "{peak} instead of {needed}");
}

/// How often the plans for `check_long_work` add 1.
const STEPS: usize = 40;

/// `pictures` is how many of them are needed at once.
fn check_long_work(plan: Plan, pictures: usize) {
    let source = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let filter = Planned {
        output: source.info().clone(),
        plan,
    };
    let clip = Clip::from_filter(vec![source.clone()], filter);
    let mut settings = RenderSettings::default();
    settings.threads = NonZeroUsize::new(4);
    let output = Output::start(&clip, (0..8).collect(), &settings).expect("a valid graph");
    let Some(memory) = output.gpu_memory().map(Arc::clone) else {
        return;
    };
    for (n, frame) in output.enumerate() {
        let expected = revontulet_testkit::render_frame(&source, n).expect("no filter fails");
        let expected: Vec<f32> = samples(&expected)
            .iter()
            .map(|sample| sample + STEPS as f32)
            .collect();
        assert_eq!(samples(&frame.expect("the plan is sound")), expected, "{n}");
    }
    let scratch = pictures * SIDE * SIDE * 16;
    let peak = memory.peak();
    assert!(peak >= scratch, "it is counted: {peak}");
    assert!(peak < scratch + SIDE * SIDE * 8, "only once: {peak}");
}

#[test]
fn wrong_work_says_what_is_wrong() {
    fn work() -> GpuWork {
        GpuWork::new(FrameProperties::default())
    }
    let plans: [(Plan, &str); 17] = [
        (
            |inputs, n| {
                let from = inputs.get(0, n)?.plane(0);
                let mut work = work();
                let mut shader = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return 0.0; }");
                for number in 0..15 {
                    shader = shader.source(&format!("source_{number}"));
                }
                let output = GpuWork::output(0);
                work.run((0..15).fold(GpuPass::new(&shader, &output), |pass, _| pass.read(&from)));
                Ok(work)
            },
            "14 sources at most",
        ),
        (
            |_, _| {
                let mut work = work();
                let scratch = work.vector_scratch(1 << 20, 1 << 20);
                let shader = "fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(0.0); }";
                work.run(GpuPass::new(&GpuShader::new(shader), &scratch));
                Ok(work)
            },
            "not supported by the GPU",
        ),
        (
            |inputs, n| {
                let from = inputs.get(0, n)?;
                let mut work = GpuWork::same(&from, FrameProperties::default());
                work.run(GpuPass::new(&copy(), &GpuWork::output(0)).read(&from.plane(0)));
                Ok(work)
            },
            "passes a frame on has passes",
        ),
        (|_, _| Ok(work()), "no pass writes plane 0"),
        (
            |_, _| {
                let mut work = work();
                let shader = GpuShader::new("\nfn pixel(at: vec2<i32>) -> f32 { return at; }");
                work.run(GpuPass::new(&shader, &GpuWork::output(0)));
                Ok(work)
            },
            ":2:",
        ),
        (
            |_, _| {
                let mut work = work();
                work.run(GpuPass::new(&copy(), &GpuWork::output(0)));
                Ok(work)
            },
            "gives 0 sources, but its shader declares 1",
        ),
        (
            |_, _| {
                let mut work = work();
                let unwritten = work.scratch(5, 3);
                work.run(GpuPass::new(&copy(), &GpuWork::output(0)).read(&unwritten));
                Ok(work)
            },
            "no pass has written",
        ),
        (
            |inputs, n| {
                let mut work = work();
                let from = inputs.get(0, n)?.plane(1);
                work.run(GpuPass::new(&copy(), &GpuWork::output(0)).read(&from));
                Ok(work)
            },
            "no plane 1",
        ),
        (
            |inputs, n| {
                let mut work = work();
                let from = inputs.get(0, n)?.plane(0);
                work.run(GpuPass::new(&copy(), &from).read(&from));
                Ok(work)
            },
            "writes an input frame",
        ),
        (
            |inputs, n| {
                let mut work = work();
                let from = inputs.get(0, n)?.plane(0);
                work.run(GpuPass::new(&copy(), &GpuWork::output(0)).read(&from));
                work.run(GpuPass::new(&copy(), &GpuWork::output(0)).read(&GpuWork::output(0)));
                Ok(work)
            },
            "reads the picture that it writes",
        ),
        (
            |inputs, n| {
                let mut work = work();
                let from = inputs.get(0, n)?.plane(0);
                let scratch = work.vector_scratch(5, 3);
                work.run(GpuPass::new(&copy(), &scratch).read(&from));
                Ok(work)
            },
            "does not compile",
        ),
        (
            |_, _| {
                let mut work = work();
                let scratch = work.scratch(0, 3);
                work.run(GpuPass::new(&GpuShader::new(""), &scratch));
                Ok(work)
            },
            "cannot be 0x3",
        ),
        (
            |_, _| {
                let mut work = work();
                let shader = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return list(0); }");
                let pass = GpuPass::new(&shader.table("list"), &GpuWork::output(0));
                work.run(pass.table(&Arc::from([])));
                Ok(work)
            },
            "a table is empty",
        ),
        (
            |_, _| Ok(in_blocks([5, 3], [17, 1], 1, false)),
            "blocks of 17x1",
        ),
        (
            |_, _| Ok(in_blocks([5, 3], [0, 1], 1, true)),
            "blocks of 0x1",
        ),
        (
            |_, _| {
                let mut work = work();
                // It makes one sample by itself.
                let shader = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return 0.0; }");
                work.run(GpuPass::new(&shader.block(1, 1), &GpuWork::output(0)));
                Ok(work)
            },
            "pixels",
        ),
        (
            |_, _| {
                let mut work = work();
                let picture = work.vector_scratch(6, 2);
                let text = "fn pixel(at: vec2<i32>) -> vec4<f32> { return vec4(0.0); }";
                work.run(GpuPass::new(&GpuShader::new(text), &picture));
                let text = "fn pixel(at: vec2<i32>) -> f32 { return wide(at)[0][0]; }";
                let shader = GpuShader::new(text).matrix_source("wide");
                work.run(GpuPass::new(&shader, &GpuWork::output(0)).read(&picture));
                Ok(work)
            },
            "wide is read as matrices, but has 6 samples in a row",
        ),
    ];
    for (plan, expected) in plans {
        let Some(result) = first_planned(plan, GpuUse::Required) else {
            return;
        };
        let error = result.expect_err("the plan is wrong").to_string();
        assert!(error.contains(expected), "{expected}: {error}");
        assert!(error.starts_with("test.planned, frame 1"), "{error}");
    }
}

/// Several samples of whole numbers share a word, which two invocations must not write.
#[test]
fn whole_numbers_are_not_made_in_blocks() {
    let clip = painted(SampleFormat::U8, PlaneLayout::Grey, 5, 3);
    let plan = |_: &GpuInputs<'_>, _| {
        let mut work = GpuWork::new(FrameProperties::default());
        let text = "fn pixels(at: vec2<i32>) -> array<f32, 1> { return array(0.0); }";
        let shader = GpuShader::new(text).block(1, 1);
        work.run(GpuPass::new(&shader, &GpuWork::output(0)));
        Ok(work)
    };
    let output = clip.info().clone();
    let clip = Clip::from_filter(vec![clip], Planned { output, plan });
    let mut settings = RenderSettings::default();
    settings.gpu = GpuUse::Required;
    let mut output = match Output::start(&clip, vec![1], &settings) {
        Err(Error::Gpu { .. }) => return,
        output => output.expect("the graph is valid"),
    };
    let error = output.next().expect("a frame was asked for");
    let error = error.expect_err("it is no picture of floats").to_string();
    assert!(error.contains("only pictures of floats"), "{error}");
}

/// The words that the engine adds to a shader do not get in the way.
#[test]
fn sources_can_have_any_name() {
    let plan: Plan = |inputs, n| {
        let from = inputs.get(0, n)?.plane(0);
        let mut work = GpuWork::new(FrameProperties::default());
        let text = "fn pixel(at: vec2<i32>) -> f32 { return parameters(at) - integer(at) + 2.0; }";
        let shader = GpuShader::new(text).source("parameters").source("integer");
        work.run(
            GpuPass::new(&shader, &GpuWork::output(0))
                .read(&from)
                .read(&from),
        );
        Ok(work)
    };
    let Some(frame) = first_planned(plan, GpuUse::Required) else {
        return;
    };
    assert_eq!(samples(&frame.expect("the plan is sound")), [2.0; 15]);
}

/// Writes what is beyond the range of its format, or no number at all.
struct Extremes {
    output: ClipInfo,
}

/// What `Extremes` writes, by column.
const EXTREMES: [f32; 5] = [f32::NAN, -3.0, 7.4, 1e30, f32::INFINITY];

impl Filter for Extremes {
    fn name(&self) -> &'static str {
        "test.extremes"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, _n: usize, _requests: &mut Requests) {}

    fn render(&self, _n: usize, _inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let mut output = context.new_frame();
        for row in output.rows_mut::<u8>(0)? {
            for (sample, value) in row.iter_mut().zip(EXTREMES) {
                *sample = value as u8;
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Extremes {
    fn plan(&self, _n: usize, _inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let mut work = GpuWork::new(FrameProperties::default());
        let shader = GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return values(at.x); }");
        work.run(
            GpuPass::new(&shader.table("values"), &GpuWork::output(0)).table(&Arc::from(EXTREMES)),
        );
        Ok(work)
    }
}

#[test]
fn extreme_values_stay_in_their_sample() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 5, 2);
    let output = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let clip = Clip::from_filter(Vec::new(), Extremes { output });
    revontulet_testkit::check_gpu(&clip, 0.0);
}

/// Looks at samples before `render`, or panics when asked for its GPU version.
struct Awkward {
    output: ClipInfo,
    panics: bool,
}

impl Filter for Awkward {
    fn name(&self) -> &'static str {
        "test.awkward"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
    }

    fn request_more(&self, n: usize, ready: &Inputs, _requests: &mut Requests) -> Result<()> {
        ready.get(0, n)?.rows::<f32>(0).map(|_| ())
    }

    fn render(&self, n: usize, inputs: &Inputs, _context: &RenderContext<'_>) -> Result<Frame> {
        inputs.get(0, n).cloned()
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        assert!(!self.panics, "broken");
        Some(self)
    }
}

impl GpuFilter for Awkward {
    fn plan(&self, _n: usize, _inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        unreachable!("`request_more` fails before this")
    }
}

#[test]
fn a_panic_when_asked_for_the_gpu_version_is_an_error() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let filter = Awkward {
        output: clip.info().clone(),
        panics: true,
    };
    let clip = Clip::from_filter(vec![clip], filter);
    let result = Output::start(&clip, vec![0], &RenderSettings::default());
    let error = result.expect_err("the filter panics").to_string();
    assert!(error.contains("panicked: broken"), "{error}");
}

/// The source has its samples in main memory here, but behind another GPU
/// filter it would not. The answer has to be the same.
#[test]
fn samples_are_out_of_reach_before_gpu_work() {
    let clip = painted(SampleFormat::F32, PlaneLayout::Grey, 5, 3);
    let filter = Awkward {
        output: clip.info().clone(),
        panics: false,
    };
    let clip = Clip::from_filter(vec![clip], filter);
    let mut settings = RenderSettings::default();
    settings.gpu = GpuUse::Required;
    let mut output = match Output::start(&clip, vec![0], &settings) {
        // `check_gpu` complains if there should be one.
        Err(Error::Gpu { .. }) => return,
        output => output.expect("the graph is valid"),
    };
    let error = output.next().expect("one frame").expect_err("no samples");
    let Error::InFilter { source, .. } = error else {
        panic!("{error}");
    };
    assert!(matches!(*source, Error::OnGpu), "{source}");
}

#[test]
fn the_gpu_can_be_switched_off() {
    let frame = first_planned(|_, _| unreachable!("it is off"), GpuUse::Off);
    let frame = frame.expect("this needs no GPU").expect("no filter fails");
    assert_eq!(samples(&frame), [ON_CPU; 15]);
}

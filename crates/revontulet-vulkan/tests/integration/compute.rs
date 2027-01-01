//! Shaders on the GPU: results, their order, and work that is turned down.

use std::sync::Arc;

use revontulet_vulkan::ComputeQueue;
use revontulet_vulkan::ComputeShader;
use revontulet_vulkan::GpuCommand;
use revontulet_vulkan::GpuError;
use revontulet_vulkan::GpuMemory;
use revontulet_vulkan::MemoryRange;
use revontulet_vulkan::ShaderRun;

use crate::common;

/// How many numbers the tests work on.
const COUNT: usize = 1000;

/// Breaks one thing.
type Change = fn(&mut ShaderRun);

/// Each result is its source times two plus the parameter.
const STEP: &str = "
    @group(0) @binding(0) var<storage, read_write> results: array<u32>;
    @group(0) @binding(1) var<storage, read> sources: array<u32>;
    @group(0) @binding(2) var<storage, read> parameters: array<u32>;
    @compute @workgroup_size(8)
    fn main(@builtin(global_invocation_id) id: vec3<u32>) {
        results[id.x] = 2u * sources[id.x] + parameters[0];
    }";

fn queue() -> Option<ComputeQueue> {
    let device = common::compute_device()?;
    Some(ComputeQueue::new(&device).expect("the device runs shaders"))
}

fn memory(queue: &ComputeQueue) -> Arc<GpuMemory> {
    Arc::new(queue.allocate(4 * COUNT).expect("there is memory"))
}

fn all(memory: &Arc<GpuMemory>) -> MemoryRange {
    MemoryRange {
        memory: Arc::clone(memory),
        offset: 0,
        size: 4 * COUNT,
    }
}

fn upload(queue: &ComputeQueue, to: &Arc<GpuMemory>, numbers: &[u32]) -> GpuCommand {
    let mut from = queue.new_upload(4 * COUNT).expect("there is memory");
    let (chunks, _) = from.bytes_mut().as_chunks_mut::<4>();
    for (chunk, number) in chunks.iter_mut().zip(numbers) {
        *chunk = number.to_ne_bytes();
    }
    GpuCommand::Upload {
        from,
        to: Arc::clone(to),
    }
}

fn step(
    shader: &Arc<ComputeShader>,
    to: &Arc<GpuMemory>,
    from: &Arc<GpuMemory>,
    parameter: u32,
) -> ShaderRun {
    ShaderRun {
        shader: Arc::clone(shader),
        memory: vec![all(to), all(from)],
        parameters: vec![parameter],
        groups: [u32::try_from(COUNT.div_ceil(8)).expect("few groups"), 1],
        work: COUNT,
    }
}

fn read(queue: &ComputeQueue, memory: &Arc<GpuMemory>) -> Vec<u32> {
    let download = queue.download(&all(memory)).expect("the copy starts");
    let bytes = download.wait().expect("the copy ends");
    let (chunks, _) = bytes.as_chunks::<4>();
    chunks.iter().copied().map(u32::from_ne_bytes).collect()
}

/// Runs `rounds` steps that each need the one before, `per_submission` at a
/// time, and checks the result.
fn check_chain(queue: &ComputeQueue, rounds: usize, per_submission: usize) {
    let shader = ComputeShader::compile(queue.device(), STEP).expect("it is sound");
    let shader = Arc::new(shader);
    let mut numbers: Vec<u32> = (0..1000).collect();
    let mut from = memory(queue);
    let mut commands = vec![upload(queue, &from, &numbers)];
    for round in 0..rounds {
        // The memory of the step before is given back while it may still run.
        let to = memory(queue);
        let parameter = u32::try_from(round).expect("few rounds");
        commands.push(GpuCommand::Run(step(&shader, &to, &from, parameter)));
        if commands.len() >= per_submission {
            queue
                .submit(std::mem::take(&mut commands))
                .expect("it is sound");
        }
        for number in &mut numbers {
            *number = number.wrapping_mul(2).wrapping_add(parameter);
        }
        from = to;
    }
    queue.submit(commands).expect("it is sound");
    assert_eq!(read(queue, &from), numbers, "{rounds} rounds");
}

#[test]
fn every_step_sees_the_one_before() {
    let Some(queue) = queue() else {
        return;
    };
    check_chain(&queue, 40, 100);
    check_chain(&queue, 40, 1);
    check_chain(&queue, 41, 3);
    // More than one submission holds.
    check_chain(&queue, 600, 1);
    check_chain(&queue, 600, 600);
}

/// The GPU can be far behind, and work that waits holds its memory.
#[test]
fn waiting_work_holds_little_memory() {
    const SIZE: usize = 64 << 20;
    let Some(queue) = queue() else {
        return;
    };
    let shader = ComputeShader::compile(queue.device(), STEP).expect("it is sound");
    let shader = Arc::new(shader);
    let from = memory(&queue);
    let numbers: Vec<u32> = (0..1000).collect();
    queue
        .submit(vec![upload(&queue, &from, &numbers)])
        .expect("it is sound");
    let mut targets = Vec::new();
    for parameter in 0..20 {
        let to = Arc::new(queue.allocate(SIZE).expect("there is memory"));
        let mut run = step(&shader, &to, &from, parameter);
        run.memory[0].size = SIZE;
        queue
            .submit(vec![GpuCommand::Run(run)])
            .expect("it is sound");
        targets.push(Arc::downgrade(&to));
        let held = targets.iter().filter(|to| to.strong_count() > 0).count();
        // This one is still held here, too.
        assert!(held <= 8, "{held} of 64 MiB after {parameter}");
        if parameter == 19 {
            let expected: Vec<u32> = numbers.iter().map(|number| 2 * number + 19).collect();
            assert_eq!(read(&queue, &to), expected, "the last one");
        }
    }
}

#[test]
fn threads_share_a_queue() {
    let Some(queue) = queue() else {
        return;
    };
    std::thread::scope(|scope| {
        for per_submission in 1..=6 {
            let queue = &queue;
            scope.spawn(move || {
                for rounds in 20..25 {
                    check_chain(queue, rounds, per_submission);
                }
            });
        }
    });
}

#[test]
fn shaders_stay_inside_their_memory() {
    let Some(queue) = queue() else {
        return;
    };
    let source = STEP.replace("sources[id.x]", "sources[id.x + 123456789u]");
    let shader = ComputeShader::compile(queue.device(), &source).expect("it is sound");
    let (from, to) = (memory(&queue), memory(&queue));
    let numbers: Vec<u32> = (0..1000).collect();
    let commands = vec![
        upload(&queue, &from, &numbers),
        GpuCommand::Run(step(&Arc::new(shader), &to, &from, 1)),
    ];
    queue.submit(commands).expect("it is sound");
    assert_eq!(read(&queue, &to), [2 * 999 + 1; COUNT], "the last one");
}

#[test]
fn wrong_work_is_an_error() {
    let Some(queue) = queue() else {
        return;
    };
    let compiled = ComputeShader::compile(queue.device(), "fn main() { nonsense }");
    assert!(matches!(compiled, Err(GpuError::Shader(_))), "no shader");
    let shader = ComputeShader::compile(queue.device(), STEP).expect("it is sound");
    let shader = Arc::new(shader);
    let (from, to) = (memory(&queue), memory(&queue));
    let changes: [(&str, Change); 8] = [
        ("its own results", |run| {
            run.memory[1] = run.memory[0].clone()
        }),
        ("too few ranges", |run| {
            run.memory.pop();
        }),
        ("no parameters", |run| run.parameters.clear()),
        ("too many groups", |run| run.groups[1] = 65_536),
        ("an uneven start", |run| run.memory[1].offset = 4),
        ("beyond the end", |run| run.memory[1].offset = 256),
        ("an overflow", |run| run.memory[1].offset = usize::MAX - 255),
        ("nothing", |run| run.memory[0].size = 0),
    ];
    for (what, change) in changes {
        let mut run = step(&shader, &to, &from, 0);
        change(&mut run);
        let result = queue.submit(vec![GpuCommand::Run(run)]);
        assert!(
            matches!(result, Err(GpuError::InvalidCommand(_))),
            "{what}: {result:?}"
        );
    }
    // The bounds checks do not work for less than one element.
    let vectors = STEP
        .replace("sources: array<u32>", "sources: array<vec4<u32>>")
        .replace("sources[id.x]", "sources[id.x].x");
    let vectors = ComputeShader::compile(queue.device(), &vectors).expect("it is sound");
    let mut run = step(&Arc::new(vectors), &to, &from, 0);
    run.memory[1].size = 12;
    let result = queue.submit(vec![GpuCommand::Run(run)]);
    assert!(
        matches!(result, Err(GpuError::InvalidCommand(_))),
        "less than one element: {result:?}"
    );
    for size in [1 << 44, usize::MAX] {
        let too_many = queue.allocate(size);
        assert!(
            matches!(too_many, Err(GpuError::NotSupported(_))),
            "{size} bytes"
        );
    }
    let large = queue.new_upload(4 * COUNT * 2).expect("there is memory");
    let result = queue.submit(vec![GpuCommand::Upload { from: large, to }]);
    assert!(
        matches!(result, Err(GpuError::InvalidCommand(_))),
        "a large upload: {result:?}"
    );
}

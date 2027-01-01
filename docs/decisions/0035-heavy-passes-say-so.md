# 0035. Heavy passes say so

## Context

Drivers reset a GPU that works on one submission for seconds. The engine divided
work between passes and only counted the samples they make. A neural network reads
thousands of numbers for each, so one pass on a large picture can take a slow GPU
seconds.

## Decision

- `GpuPass::reads_per_sample` states about how often the shader reads for a
  sample. Without it, a pass counts as light.
- The engine cuts a pass that takes too long into bands of rows. Each is a run of
  its own, which a number in its parameters starts at its first row.
- The number only changes how work is divided, never the result.

## Consequences

- Plugins that state nothing keep working as before, and may still be too heavy
  for a slow GPU.
- It is an estimate by the author. Counting in the shader's text was ruled out, as
  loops can depend on samples. Measuring needs timers on the GPU, which means more
  unsafe code.
- A band has eight rows at least. A sample that takes very long by itself cannot be
  cut.

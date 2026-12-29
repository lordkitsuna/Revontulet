# 0016. GPU filters describe their work

## Context

Plugins need the GPU without Vulkan, unsafe code or worries about memory
(decision 0015).

## Decision

- `Filter::gpu` offers a `GpuFilter`. Its `plan` returns plain data: passes that
  each run a WGSL function `pixel` for every sample of one picture. The engine
  adds the functions that read sources, numbers and tables.
- `GpuFrame` has no samples to read. `Frame::rows` never copies from the GPU: the
  engine moves frames before a CPU filter or the caller gets them.
- `request_more` of a GPU filter sees frames without samples.
- Each filter stays on the GPU or the CPU for a whole render. Nothing falls back
  halfway. `RenderSettings::gpu` chooses.
- `revontulet-vulkan` turns down shaders that declare memory of their own.
- Every filter still needs `render`, for machines without a GPU.
  `check_gpu` in the testkit compares the two.
- Frames on the GPU have a memory budget of their own.

## Consequences

Shaders cannot share memory within a workgroup yet, which some filters could use
to run faster. A lone GPU filter between CPU filters pays for two copies. Mistakes
in a shader show when it first runs.

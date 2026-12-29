# 0017. Filters that pass frames on stay out of the way

## Context

`trim`, `splice` and `set_colour` never touch samples. As CPU filters they would
force every frame off the GPU and back (decision 0016).

## Decision

- `GpuFilter::only_passes_frames_on` says that all of a filter's work is
  `GpuWork::same`.
- Such a filter takes frames wherever they are, so it causes no copies.
- It is no reason to use a GPU. A script with nothing else opens none.
- Sources look through it when they decide whether to leave frames on the GPU.

## Consequences

A filter that claims this and has other work still gives the right result, only
with more copies.

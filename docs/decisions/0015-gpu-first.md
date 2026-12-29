# 0015. GPU first

## Context

Copying decoded frames to main memory and filtering them on the CPU wastes most of
a GPU. Decision 0001 left GPU filters out of version 1. Decision 0009 gave each
source thread its own device, whose frames no other device can read.

## Decision

- Work goes to the GPU where it can do it. The CPU does the rest, and everything
  on machines without a usable GPU. This replaces "no GPU filters" in 0001.
- The program shares one Vulkan device. One lock guards its queues. This replaces
  the rule in 0009.
- GPU filters are WGSL shaders. `naga` checks and translates them, with bounds
  checks. Plugins contain no Vulkan and no unsafe code.
- Unsafe code stays in the `vulkan` module of `revontulet-vulkan`. The engine may
  depend on that crate.
- Built-in filters keep a CPU version, which tests compare with the GPU's.

## Consequences

Results may differ between GPU and CPU by a rounding step. A GPU reset can end a
render, since its frames are lost. `naga` brings 20 crates along.

# 0012. The main benchmark runs on the desktop for now

## Context

The main benchmark was meant for an integrated GPU, and milestone 4 for AMD and
Intel. The maintainer has only a desktop with a discrete AMD GPU available, and
decided to go by that for now.

## Decision

- The main benchmark (`crates/revontulet/examples/benchmark.rs`, with the clip
  of `scripts/gen-benchmark-clip.sh`) is measured on a Radeon RX 6800 XT with
  RADV (Mesa 26.3) and a Ryzen 9 7900X3D, writing to `/dev/null`.
- It takes 2.8 ms per frame, copying back included. The target is at most 3.0.
- Intel and integrated GPUs count as untested. Tests and a target for them are
  added when such machines are available.

## Consequences

Milestone 4 can end without them. The number says little about slower machines.
The GPU's video engine is the limit: FFmpeg's own Vulkan decoding takes 3.0 ms,
and decoding with 24 CPU threads takes 1.9.

# 0022. Users bring the weights of large networks

## Context

The strongest denoisers are neural networks. Their weights have up to 131 MB. Programs that
run networks (ONNX Runtime, TensorRT) are large dependencies with much unsafe code, and tied to
some vendors' GPUs.

## Decision

- `plugins/networks` runs FFDNet and the network of DPIR with ordinary shaders. The CPU can too,
  slowly.
- Users download the weights and name the file. Nothing here downloads or contains them.
- PyTorch's files are programs for its `pickle` machine, which can do anything. Our reader knows
  the steps that tables of numbers need, and refuses all others.
- Each network is written by hand. There is no reader for networks as such, like ONNX.
- Frames are cut into overlapping tiles, so that no picture on the GPU exceeds 512 MiB. Vulkan
  promises only 128 MiB, but desktop GPUs allow 1 GiB or more, and small tiles cost up to
  twice the work.

## Consequences

A network needs some hundred lines of Rust, if its layers are like those that are there. Tests
use tiny networks with random weights. GPUs that allow less than 512 MiB fail on large frames.

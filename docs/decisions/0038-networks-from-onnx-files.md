# 0038. Networks are read from ONNX files

## Context

0022 wrote each network by hand and ruled out a reader for ONNX. But most networks for video are
published as ONNX, and plugins had no way to run one. ONNX Runtime remains a large dependency.

## Decision

This replaces "Each network is written by hand" in 0022.

- `plugins/networks` reads the steps of a network from an ONNX file and runs them with its own
  shaders. `run_network` does it for a clip.
- `NetworkModel` is public, so other plugins can use it.
- It knows the steps that real models use. Any other is an error that names it.
- The networks written by hand become the same list of operations, and run the same way.
- Tiles overlap by as much as a network looks around, by 64 samples at most. They make means of
  whole pictures together, as each tile's own would show as an edge.

## Consequences

A new network needs no Rust, unless it has a new step. Networks with means need more memory, as all
tiles are kept until the last mean. Networks with attention are not supported yet.

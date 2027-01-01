# 0039. Networks get their planes from closures

## Context

RIFE takes two frames, the time between them, and the place of each sample. `run_network` only
gives a network one frame.

## Decision

- `NetworkInputs` lists what fills the planes that a network gets: planes of a frame of any clip,
  a number, or a place. Closures say which frame and which number, from the number of the frame
  to make. `NetworkModel::run` takes the list.
- `rife` is built on the same parts. It shows old frames as they are, and the nearer one at a
  change of scene.
- That change is found by the mean difference of both frames. It is a part of the network's own
  steps, so there is one way for the GPU and the CPU, and no frame goes back from the GPU.
- Files from vs-mlrt's folder `rife` are supported, as they leave places to the caller. Those in
  `rife_v2` work out sizes as they run, which 0038 does not read.

## Consequences

Plugins can use networks for several frames without shaders of their own. A network runs at a
change of scene too, though its result is not shown.

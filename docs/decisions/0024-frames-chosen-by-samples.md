# 0024. Frames chosen by samples

## Context

Scripts treat some frames in another way, by what is in them. VapourSynth has `FrameEval` for that:
it calls the script again for each frame. Here a script only builds the graph, so that it can be
checked and planned before the first frame.

## Decision

`pick_by` shows one of several clips in each frame. The first sample of another clip is the number of
the clip to show. That clip is made by filters, mostly `plane_average` and `calculate`.

`pick_by` works on the CPU. Only there can a filter read samples before it names all of its frames
(0016). So clips that are not chosen make nothing. The first clip always makes its frame: asked
for in time, it keeps sources in order, which 0019 cannot do for frames that are named later.

## Consequences

All possible results have to be in the graph from the start. Frames pass through main memory, which
costs a copy from the GPU and back. The choice should be a crop of one sample. A source that only
another clip reads can still be sent back.

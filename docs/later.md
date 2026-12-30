# Later

Work that is agreed on but not started. Remove an entry when it is done.

## After milestone 6: decode with every video engine of a GPU

One video uses one engine, though some cards have two. Measured on a Radeon RX
6800 XT with the main benchmark (decision 0012, whose "limit" is that of one
engine):

| Copies at once | Time per frame, all together |
|---|---|
| 1 | 2.85 ms |
| 2, seemingly on two engines | 1.5 ms |
| 2, seemingly on one engine | 2.4 ms |
| 4 | 1.2 ms |

- RADV offers one decode queue for each device, so this takes two devices, each
  decoding every other group of pictures. The kernel chooses the engines, and
  may choose the same one twice.
- The second group's frames wait until the first is done: about 3 MB each at
  1080p. That has to stay within the memory budget.

## A faster `nl_means` on the GPU

On a Radeon RX 6800 XT a 1080p frame takes 12 ms with the default settings
(43 ms on a Ryzen 9 7900X3D). Storing the squared differences first, in a pass of
their own, gave 11.1 ms whatever the patch size, so that version seems to wait
for memory. Two ideas: work on strips of the picture that fit into the GPU's
cache, or let shaders share memory within a workgroup, which needs an addition to
`GpuShader`.

## When the machines are available

- Tests on an integrated GPU, and a benchmark target for it (decision 0012). The tests have
  run on an Arc A750 with Mesa's ANV.

## HEVC film grain across seeks

A film grain message holds until its sequence ends. One that comes with a frame
that is no keyframe is not known after a seek to a later clean random access
picture, so the frames come without grain and without an error. This affects
Vulkan and the CPU decoders, and only files with open groups of pictures. The
index would have to note every such message, which means reading the start of
every packet when a file is opened first.

## Speed of Retinex on slow GPUs

Its counting passes write little but read every sample 16 times. The engine splits
long work by samples written, so it does not see that. At 8K that is about 2.7
billion reads for one frame. Measure it on an integrated GPU.

## Uneven speed on the GPU

Some 1080p renders on the Radeon take 0.4 to 0.8 ms per frame longer than others,
even without a filter. Sources going back is not the reason (decision 0019).

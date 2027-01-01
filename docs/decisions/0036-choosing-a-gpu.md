# 0036. Choosing a GPU

## Context

With several GPUs, the one that decodes the most codecs is used, so that frames
stay on it. That can be a slow one beside a fast one, and nobody could change it.

## Decision

- The environment variable `REVONTULET_GPU` names the GPU: by a part of its name,
  or by its place in the list of `revontulet gpus`, counted from 1. The automatic
  choice stays.
- It is no setting of a workflow or a clip: those move between computers, and one
  program shares one GPU.
- A name that fits no GPU is an error for every render with a filter for the GPU,
  even with `GpuUse::Auto`. Without any GPU, the CPU still does the work.
- `revontulet::gpus` lists the GPUs with a type of its own.

## Consequences

- A typing mistake does not end in a slow render on the CPU. Decoding alone says
  why it goes on there.
- Places can change when a GPU is added. Names are safer.
- Several GPUs at once stay out of reach.

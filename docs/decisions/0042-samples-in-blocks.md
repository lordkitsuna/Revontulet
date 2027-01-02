# 0042. Shaders can make samples in blocks

## Context

A shader makes one sample at a time. In a neural network, neighbours then read the same weights and
samples again. On an Arc A750, such reads took most of the time, not arithmetic.

## Decision

`GpuShader::block` lets a shader have a function `pixels`, which returns up to 16 samples that lie
next to each other. Only pictures of floats can be made so: whole numbers share words in memory. The
engine puts the 32 invocations of a group in one row. What follows from the row alone is then read
once for all of them.

`GpuShader::matrix_source` reads four vectors with one check of the bounds.

A way to write to any place was not chosen: two invocations could then write the same one, and a part
of a picture could stay unwritten.

## Consequences

Networks on that card take about half the time, without a new feature of the GPU. Results change by
rounding alone. Shaders with one sample at a time stay as they are. Integer pictures need a pass of
their own after one in blocks. What is best for other GPUs was not measured yet.

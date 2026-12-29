# Filters

What each does is in the documentation of `FiltersExt`, and the reasons are in
decision 0014. This file holds how they were tested and how fast they are.

## Compared with zimg

On 2026-12-29, against FFmpeg 8.1's `zscale`, which uses zimg, on one 720p frame
of a fractal with noise, without dithering:

- `resize` in 8 bits with Spline36, Lanczos, bicubic and bilinear: no sample
  differs by more than 1, and fewer than 0.4% differ at all.
- `convert` from limited 8 bits to full 16 bits: equal.
- Moving chroma from left to centre: no sample differs by more than 1.
- To 4:4:4 in 10 bits, and to the matrix of BT.601 in 8 bits: at most 3 and 4
  apart. Fewer than 8% and 0.4% of the samples differ.
- To BT.2020 in 10 bits: against the same formulas in double precision, 0.003% of
  the Y samples of `convert` are off by one, and 24% of those of zimg.
- To RGB, linear light, BT.2020 and DCI-P3 in floats: at most 0.009 apart for
  colours from 0 to 1. Outside, zimg turns negative light into 0. `convert`
  keeps it.
- zimg also applies its kernel to planes that keep their size, so Mitchell's
  bicubic blurs them. `resize` and `convert` leave such planes alone.

## Speed

1080p 8-bit 4:2:0, one thread, milliseconds per frame, without the decoding:

| Filter | Time |
|---|---|
| `resize` to 854x480, Spline36 | 3 |
| `convert` to 10-bit 4:4:4 | 16 |
| `convert` to the matrix of BT.601 | 20 |
| `convert` to BT.2020 through light, 10 bits | 170 |
| `nl_means` with default settings | 1250 |

Frames are made in parallel, so a machine with many cores hides much of this.
The curves (`powf`) and the patch comparisons are where time could be saved.

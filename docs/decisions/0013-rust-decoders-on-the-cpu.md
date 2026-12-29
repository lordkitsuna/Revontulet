# 0013. Rust decoders on the CPU

## Context

`docs/cpu-decoders.md` compares the candidates. The maintainer approved six.

## Decision

- `Decoder::Cpu` uses `rust_h264`, `heifer-hevc-dec`, `heifer-av1-dec`,
  `rusty_vp9`, `vp8-decoder` and `oxideav-ffv1`. `Decoder::Auto` tries Vulkan,
  then these, then FFmpeg, which replaces that point of 0011.
- Versions are exact. A new one passes the tests of that document first.
- FFmpeg keeps RGB, transparency, FFV1 before version 3, HEVC with hidden
  pictures, H.264 and HEVC with film grain, and H.264 that is interlaced, lacks
  frames or has several slices per picture: `rust_h264` hides damage in those.
- Pictures carry their frame's number. For H.264, which returns none, the picture
  order count has to match. A frame that does not come out is an error.
- Properties come from the header parsers of `revontulet-vulkan`, without a GPU.
- Pictures over 2^27 pixels are refused.

## Consequences

Files the GPU refuses often need no FFmpeg. The build has 19 more crates.
`Cargo.lock` also lists `serde` and `serde_derive`, which are never built.

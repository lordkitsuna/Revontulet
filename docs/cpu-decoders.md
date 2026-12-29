# Rust CPU decoders

The candidates for decoding on the CPU without FFmpeg, tested in December 2026
(milestone 5). This records measurements. Which crates are used is
decision 0013.

## How they were tested

Every candidate decoded the same packets, and the CRC32 of each frame was
compared with FFmpeg's software decode. The streams: about 100 clips made with
x264, x265, libvpx, libaom, SVT-AV1 and FFmpeg's FFV1 encoder, and about 700 from
the public conformance collections of FFmpeg and libaom. Left out are the streams
FFmpeg does not fully decode, and FFV1 version 1. All candidates ran in a
container without network access.

- Exact: every frame is right, in the right order.
- Refused: the decoder reported an error.
- Wrong: other frames, missing or extra frames, or a panic.

## Results

This table is generated from the test output.

| Codec | Format | Crate | Exact | Refused | Wrong |
|---|---|---|---|---|---|
| AV1 | 4:0:0 10-bit | heifer-av1-dec 1.11.0 | 1 |  |  |
| AV1 | 4:0:0 10-bit | nanocodec-av1 0.17.0 | 1 |  |  |
| AV1 | 4:0:0 10-bit | rav1d 1.1.0 | 1 |  |  |
| AV1 | 4:0:0 10-bit | rav1d-safe 0.8.1 | 1 |  |  |
| AV1 | 4:0:0 8-bit | heifer-av1-dec 1.11.0 | 1 |  |  |
| AV1 | 4:0:0 8-bit | nanocodec-av1 0.17.0 | 1 |  |  |
| AV1 | 4:0:0 8-bit | rav1d 1.1.0 | 1 |  |  |
| AV1 | 4:0:0 8-bit | rav1d-safe 0.8.1 | 1 |  |  |
| AV1 | 4:2:0 10-bit | heifer-av1-dec 1.11.0 | 27 |  |  |
| AV1 | 4:2:0 10-bit | nanocodec-av1 0.17.0 | 27 |  |  |
| AV1 | 4:2:0 10-bit | rav1d 1.1.0 | 27 |  |  |
| AV1 | 4:2:0 10-bit | rav1d-safe 0.8.1 | 27 |  |  |
| AV1 | 4:2:0 8-bit | nanocodec-av1 0.17.0 | 104 |  |  |
| AV1 | 4:2:0 8-bit | rav1d 1.1.0 | 104 |  |  |
| AV1 | 4:2:0 8-bit | rav1d-safe 0.8.1 | 104 |  |  |
| AV1 | 4:2:0 8-bit | heifer-av1-dec 1.11.0 | 102 |  | 2 |
| AV1 | 4:2:2 10-bit | heifer-av1-dec 1.11.0 | 1 |  |  |
| AV1 | 4:2:2 10-bit | nanocodec-av1 0.17.0 | 1 |  |  |
| AV1 | 4:2:2 10-bit | rav1d 1.1.0 | 1 |  |  |
| AV1 | 4:2:2 10-bit | rav1d-safe 0.8.1 | 1 |  |  |
| AV1 | 4:4:4 8-bit | heifer-av1-dec 1.11.0 | 1 |  |  |
| AV1 | 4:4:4 8-bit | nanocodec-av1 0.17.0 | 1 |  |  |
| AV1 | 4:4:4 8-bit | rav1d 1.1.0 | 1 |  |  |
| AV1 | 4:4:4 8-bit | rav1d-safe 0.8.1 | 1 |  |  |
| FFV1 | 4:0:0 8-bit | oxideav-ffv1 0.0.13 | 1 |  |  |
| FFV1 | 4:2:0 10-bit | oxideav-ffv1 0.0.13 | 1 |  |  |
| FFV1 | 4:2:0 16-bit | oxideav-ffv1 0.0.13 | 1 |  |  |
| FFV1 | 4:2:0 8-bit | oxideav-ffv1 0.0.13 | 6 |  |  |
| FFV1 | 4:2:2 10-bit | oxideav-ffv1 0.0.13 | 2 |  |  |
| FFV1 | 4:2:2 8-bit | oxideav-ffv1 0.0.13 | 1 |  |  |
| FFV1 | 4:4:4 10-bit | oxideav-ffv1 0.0.13 | 1 |  |  |
| FFV1 | 4:4:4 8-bit | oxideav-ffv1 0.0.13 | 1 |  |  |
| FFV1 | RGB 8-bit | oxideav-ffv1 0.0.13 | 0 |  | 1 |
| H.264 | 4:2:0 10-bit | nanocodec-h264 0.17.0 | 6 |  |  |
| H.264 | 4:2:0 10-bit | oxideav-h264 0.2.3 | 6 |  |  |
| H.264 | 4:2:0 10-bit | rust_h264 0.6.1 | 6 |  |  |
| H.264 | 4:2:0 10-bit | rusty_h264-decoder 1.0.0 | 6 |  |  |
| H.264 | 4:2:0 10-bit, interlaced | nanocodec-h264 0.17.0 | 3 |  |  |
| H.264 | 4:2:0 10-bit, interlaced | oxideav-h264 0.2.3 | 3 |  |  |
| H.264 | 4:2:0 10-bit, interlaced | rust_h264 0.6.1 | 3 |  |  |
| H.264 | 4:2:0 10-bit, interlaced | rusty_h264-decoder 1.0.0 | 3 |  |  |
| H.264 | 4:2:0 8-bit | nanocodec-h264 0.17.0 | 113 | 1 | 2 |
| H.264 | 4:2:0 8-bit | rust_h264 0.6.1 | 112 | 4 |  |
| H.264 | 4:2:0 8-bit | rusty_h264-decoder 1.0.0 | 109 | 7 |  |
| H.264 | 4:2:0 8-bit | oxideav-h264 0.2.3 | 106 |  | 10 |
| H.264 | 4:2:0 8-bit, interlaced | nanocodec-h264 0.17.0 | 72 |  |  |
| H.264 | 4:2:0 8-bit, interlaced | rust_h264 0.6.1 | 72 |  |  |
| H.264 | 4:2:0 8-bit, interlaced | rusty_h264-decoder 1.0.0 | 72 |  |  |
| H.264 | 4:2:0 8-bit, interlaced | oxideav-h264 0.2.3 | 70 |  | 2 |
| H.264 | 4:2:2 10-bit | nanocodec-h264 0.17.0 | 9 |  |  |
| H.264 | 4:2:2 10-bit | oxideav-h264 0.2.3 | 9 |  |  |
| H.264 | 4:2:2 10-bit | rust_h264 0.6.1 | 9 |  |  |
| H.264 | 4:2:2 10-bit | rusty_h264-decoder 1.0.0 | 0 | 9 |  |
| H.264 | 4:2:2 10-bit, interlaced | oxideav-h264 0.2.3 | 3 |  |  |
| H.264 | 4:2:2 10-bit, interlaced | rust_h264 0.6.1 | 3 |  |  |
| H.264 | 4:2:2 10-bit, interlaced | nanocodec-h264 0.17.0 | 0 | 3 |  |
| H.264 | 4:2:2 10-bit, interlaced | rusty_h264-decoder 1.0.0 | 0 | 3 |  |
| H.264 | 4:2:2 8-bit | nanocodec-h264 0.17.0 | 3 |  |  |
| H.264 | 4:2:2 8-bit | oxideav-h264 0.2.3 | 3 |  |  |
| H.264 | 4:2:2 8-bit | rust_h264 0.6.1 | 3 |  |  |
| H.264 | 4:2:2 8-bit | rusty_h264-decoder 1.0.0 | 0 | 3 |  |
| H.264 | 4:4:4 10-bit | nanocodec-h264 0.17.0 | 1 |  |  |
| H.264 | 4:4:4 10-bit | oxideav-h264 0.2.3 | 1 |  |  |
| H.264 | 4:4:4 10-bit | rust_h264 0.6.1 | 0 | 1 |  |
| H.264 | 4:4:4 10-bit | rusty_h264-decoder 1.0.0 | 0 | 1 |  |
| H.264 | 4:4:4 8-bit | nanocodec-h264 0.17.0 | 1 |  |  |
| H.264 | 4:4:4 8-bit | oxideav-h264 0.2.3 | 1 |  |  |
| H.264 | 4:4:4 8-bit | rust_h264 0.6.1 | 0 | 1 |  |
| H.264 | 4:4:4 8-bit | rusty_h264-decoder 1.0.0 | 0 | 1 |  |
| HEVC | 4:0:0 8-bit | heifer-hevc-dec 1.12.0 | 1 |  |  |
| HEVC | 4:0:0 8-bit | rust_h265 0.5.0 | 1 |  |  |
| HEVC | 4:0:0 8-bit | rusty_h265 1.0.0 | 1 |  |  |
| HEVC | 4:2:0 10-bit | heifer-hevc-dec 1.12.0 | 13 |  |  |
| HEVC | 4:2:0 10-bit | rust_h265 0.5.0 | 13 |  |  |
| HEVC | 4:2:0 10-bit | rusty_h265 1.0.0 | 13 |  |  |
| HEVC | 4:2:0 12-bit | heifer-hevc-dec 1.12.0 | 1 |  |  |
| HEVC | 4:2:0 12-bit | rust_h265 0.5.0 | 1 |  |  |
| HEVC | 4:2:0 12-bit | rusty_h265 1.0.0 | 1 |  |  |
| HEVC | 4:2:0 8-bit | rust_h265 0.5.0 | 169 | 1 | 3 |
| HEVC | 4:2:0 8-bit | heifer-hevc-dec 1.12.0 | 168 | 5 |  |
| HEVC | 4:2:0 8-bit | rusty_h265 1.0.0 | 168 | 5 |  |
| HEVC | 4:2:2 10-bit | heifer-hevc-dec 1.12.0 | 5 |  |  |
| HEVC | 4:2:2 10-bit | rusty_h265 1.0.0 | 5 |  |  |
| HEVC | 4:2:2 10-bit | rust_h265 0.5.0 | 0 | 5 |  |
| HEVC | 4:2:2 8-bit | heifer-hevc-dec 1.12.0 | 1 |  |  |
| HEVC | 4:2:2 8-bit | rusty_h265 1.0.0 | 1 |  |  |
| HEVC | 4:2:2 8-bit | rust_h265 0.5.0 | 0 | 1 |  |
| HEVC | 4:4:4 10-bit | heifer-hevc-dec 1.12.0 | 1 |  |  |
| HEVC | 4:4:4 10-bit | rust_h265 0.5.0 | 1 |  |  |
| HEVC | 4:4:4 10-bit | rusty_h265 1.0.0 | 1 |  |  |
| HEVC | 4:4:4 12-bit | heifer-hevc-dec 1.12.0 | 3 | 1 |  |
| HEVC | 4:4:4 12-bit | rust_h265 0.5.0 | 3 | 1 |  |
| HEVC | 4:4:4 12-bit | rusty_h265 1.0.0 | 3 | 1 |  |
| HEVC | 4:4:4 8-bit | heifer-hevc-dec 1.12.0 | 2 |  |  |
| HEVC | 4:4:4 8-bit | rust_h265 0.5.0 | 2 |  |  |
| HEVC | 4:4:4 8-bit | rusty_h265 1.0.0 | 2 |  |  |
| VP8 | 4:2:0 8-bit | oxideav-vp8 0.2.13 | 23 |  |  |
| VP8 | 4:2:0 8-bit | vp8-decoder 0.1.3 | 23 |  |  |
| VP9 | 4:2:0 10-bit | nanocodec-vp9 0.17.0 | 2 |  |  |
| VP9 | 4:2:0 10-bit | rusty_vp9 0.4.0 | 2 |  |  |
| VP9 | 4:2:0 12-bit | nanocodec-vp9 0.17.0 | 2 |  |  |
| VP9 | 4:2:0 12-bit | rusty_vp9 0.4.0 | 2 |  |  |
| VP9 | 4:2:0 8-bit | rusty_vp9 0.4.0 | 221 |  | 1 |
| VP9 | 4:2:0 8-bit | nanocodec-vp9 0.17.0 | 220 | 1 | 1 |
| VP9 | 4:2:2 10-bit | nanocodec-vp9 0.17.0 | 1 |  |  |
| VP9 | 4:2:2 10-bit | rusty_vp9 0.4.0 | 1 |  |  |
| VP9 | 4:2:2 12-bit | nanocodec-vp9 0.17.0 | 1 |  |  |
| VP9 | 4:2:2 12-bit | rusty_vp9 0.4.0 | 1 |  |  |
| VP9 | 4:2:2 8-bit | nanocodec-vp9 0.17.0 | 2 |  |  |
| VP9 | 4:2:2 8-bit | rusty_vp9 0.4.0 | 2 |  |  |
| VP9 | 4:4:0 10-bit | nanocodec-vp9 0.17.0 | 1 |  |  |
| VP9 | 4:4:0 10-bit | rusty_vp9 0.4.0 | 1 |  |  |
| VP9 | 4:4:0 12-bit | nanocodec-vp9 0.17.0 | 1 |  |  |
| VP9 | 4:4:0 12-bit | rusty_vp9 0.4.0 | 1 |  |  |
| VP9 | 4:4:0 8-bit | nanocodec-vp9 0.17.0 | 1 |  |  |
| VP9 | 4:4:0 8-bit | rusty_vp9 0.4.0 | 1 |  |  |
| VP9 | 4:4:4 10-bit | nanocodec-vp9 0.17.0 | 2 |  |  |
| VP9 | 4:4:4 10-bit | rusty_vp9 0.4.0 | 2 |  |  |
| VP9 | 4:4:4 12-bit | nanocodec-vp9 0.17.0 | 1 |  |  |
| VP9 | 4:4:4 12-bit | rusty_vp9 0.4.0 | 1 |  |  |
| VP9 | 4:4:4 8-bit | nanocodec-vp9 0.17.0 | 2 |  |  |
| VP9 | 4:4:4 8-bit | rusty_vp9 0.4.0 | 2 |  |  |

Behind the failures:

- `heifer-av1-dec`, wrong: two streams with spatial layers. It returns both
  layers, FFmpeg only the upper one.
- `rust_h264`, refused: 4:4:4, lossless, slice groups, SP/SI slices.
- `rust_h265`, wrong: `ENTP_A`, `ENTP_B` and `TSKIP_A_MS`. Its frames differ
  without any error.
- `heifer-hevc-dec`, refused: streams that start with pictures lacking their
  references (`RAP_A`, `RAP_B`, `NoOutPrior_A`), `DELTAQP_A_BRCM`, and 3D-HEVC.
- `rusty_vp9` and `nanocodec-vp9`, wrong: `vp90-2-16-intra-only`. The first
  returns no frames, the second panics.
- `oxideav-ffv1`, wrong: RGB. Its planes were compared without converting them,
  so this says nothing about the decoder.

## Speed

1080p, milliseconds per frame, on a 24-core Threadripper 3960X. Only comparable
with each other.

| Clip | Decoder | 1 thread | 16 threads |
|---|---|---|---|
| H.264 8-bit | FFmpeg | 32 | 9.5 |
| | `rust_h264` | 57 | 10.0 |
| | `rusty_h264-decoder` | 30 | 43 |
| | `nanocodec-h264` | 40 | no threads |
| HEVC 8-bit | FFmpeg | 19 | 7.1 |
| | `rust_h265` | 35 | 8.4 |
| | `rusty_h265` | 22 | no threads |
| | `heifer-hevc-dec` | 37 | 18 |
| AV1 10-bit, 4 tile columns | FFmpeg (dav1d) | 8.4 | 3.5 |
| | `rav1d` | 8.2 | 3.7 |
| | `heifer-av1-dec` | 12 | 9.1 |
| | `rav1d-safe` | 13 | 10 |
| | `nanocodec-av1` | 9.5 | no threads |
| VP9 8-bit | FFmpeg | 12 | 7.4 |
| | `rusty_vp9` | 15 | no threads |
| | `nanocodec-vp9` | 13 | no threads |
| VP8 | FFmpeg | 7.2 | 3.0 |
| | `vp8-decoder` | 10 | no threads |
| FFV1 4:2:2 10-bit, 24 slices | FFmpeg | 217 | 27 |
| | `oxideav-ffv1` | 163 | 31 |

With threads, `rust_h264`, `rust_h265`, `heifer-*`, `rav1d` and `rav1d-safe` gave
the same conformance results as with one (`oxideav-ffv1` was not compared).

## Damaged streams

Every candidate except `oxideav-h264` and `oxideav-vp8` decoded thousands of
damaged streams. `rust_h264`, `rust_h265`,
`rav1d-safe`, `rusty_vp9`, `vp8-decoder` and `nanocodec` also ran under
AddressSanitizer.

- `rav1d` 1.1.0 failed in every run. With one thread it aborts the process: it
  panics inside an `extern "C"` function, which cannot be caught
  (`src/decode.rs:4997`). With four threads it hangs.
- `rust_h264` leaves out a damaged slice without an error if another slice of the
  picture is good. The picture and those that lean on it are then wrong.
- VP8 and VP9 packets that are cut short decode to wrong pictures without an
  error, with these crates and with FFmpeg. The formats have no check.
- None of the others panicked, crashed or hung, and AddressSanitizer found
  nothing. `rusty_vp9` took up to a second and 530 MiB for one small stream.

## Starting in the middle

The H.264 and HEVC candidates start correctly at closed and open groups of
pictures. None starts at an H.264 intra refresh: `rust_h264` returns wrong frames
without an error, the others none. FFmpeg does start there.

## In Revontulet

`Decoder::Cpu` was compared with `Decoder::Ffmpeg` on about 100 of the made
clips and some more formats, frame by frame. All frames it gave were the same,
except where FFmpeg 7.1 is wrong itself (HEVC with 16-pixel blocks, see
`pitfalls.md`).

Not covered: HEVC film grain that starts at a frame which is no keyframe, after a
seek to a later open group of pictures. The frames then come without grain, as
they do with Vulkan. `later.md` has more.

The main benchmark (decision 0012, 1080p H.264) takes 2.9 ms per frame with
Vulkan, 1.9 with FFmpeg and 5.6 with `Decoder::Cpu`.

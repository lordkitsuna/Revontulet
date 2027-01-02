# Pitfalls

What drivers, libraries and formats get wrong. The Vulkan and stream notes come
from Foxden's `docs/pitfalls.md` (commit b0d540c).

## Vulkan drivers

- Mesa's ANV (Intel) hides Vulkan Video unless `ANV_DEBUG` names `video-decode`
  (Mesa 26.3.1). Without it the device has no video extension and no video queue.
  Mesa reads the variable once, when the driver loads. H.265 also needs the HuC
  firmware. Mesa can be built without H.264 and H.265. With it, all our decoding tests
  but those of VP9 pass on an Arc A750.
- ANV (Mesa 26.3.2, Arc A750) now and then has a VP9 decoder that gets every inter frame wrong,
  from the first to the last, with right key frames. FFmpeg's Vulkan decoder did so in one run of
  40. Clearing the session's memory first does not help. `driver_quirks` refuses VP9 there.
  Decode a clip a hundred times before trusting a newer version.
- RADV (Mesa 26.3) decodes every inter frame of 10-bit VP9 (profile 2) wrong, in
  FFmpeg's Vulkan decoder too. `driver_quirks` refuses it. Try again with newer
  Mesa versions, using `vp9_profile2.ivf`.
- RADV H.264: the output images are separate from the reference images, which
  cannot be read back. Sizes 64x64 to 4096x4096. The decode queue cannot copy, so
  copy on another queue.
- VP9 needs the `videoDecodeVP9` device feature, not only its extension.
- AV1: `LoopRestorationSize` is log2 of the unit size less 5. In samples, frames
  decode wrong and some hang the video engine. CDEF secondary strengths go as
  coded (3, not the specification's 4).
- An unsupported profile answers `vkGetPhysicalDeviceVideoCapabilitiesKHR` with
  `VK_ERROR_VIDEO_PROFILE_*_NOT_SUPPORTED_KHR` or `FORMAT_NOT_SUPPORTED`.
- In `vkCmdBeginVideoCodingKHR` the picture being decoded has slot index -1. In
  `vkCmdDecodeVideoKHR` its setup slot has the real index.
- On RADV (Mesa 26.3, RX 6800 XT) `let above = rows;` in a shader, with `rows` a
  `var<private>` array of arrays that changes later, gave wrong numbers. lavapipe gave the
  right ones. Whether RADV or naga is at fault is not known. Copy such arrays element by
  element.
- RADV rounds a product and the sum after it once, as `fma` does; ANV and llvmpipe round twice.
  With `x * 1e36 + 1e30` and a remainder after it, results differ completely. Vulkan allows
  both, so tests must not depend on it.
- Vulkan only promises 65,535 workgroups in each direction. Pictures between passes can have more
  rows than that.
- llvmpipe compiles large shaders slowly: one with six copies of its code took minutes, and as a
  loop seconds.
- A `var` array that is read by a number in a loop goes to the GPU's main memory on ANV. Variables of
  their own stayed in registers, and made the paths of `eedi3` nearly twice as fast.
- ANV can time every run of a shader: set `INTEL_MEASURE=dispatch,file=times.csv`. With
  `INTEL_DEBUG=cs` it also prints what it made of each shader, such as how often it reads memory.
- A loader without any driver answers `vkCreateInstance` with
  `VK_ERROR_INCOMPATIBLE_DRIVER`.

## naga

- A function named `read` makes others look cyclic, and the shader does not compile. The
  message names those others. naga takes the `read` of `var<storage, read>` for it.

## vulkanalia

- A pointer in a create info must point to something that outlives the call.
  Looping over a `const` array copies each element, so its pointer dangles. Keep
  such tables `static` and loop by reference.
- Wrappers that return arrays of extensible structures give the driver
  uninitialised memory. Call the raw command with `Default` structures.
- `get_physical_device_queue_family_properties2` leaves `pNext` unset. Use the raw
  command.
- The `StdVideo*` structures have no `Default`. `StdZeroedExt::zeroed` makes them.

## cros-codecs

- `Nalu::next` takes the rest of the buffer as the last NAL unit, so streams want
  whole units.
- Its H.264 picture order count type 1 is wrong. `PictureOrder` follows 8-9.
- It rejects H.264 types 17, 18 and 22 to 31, and H.265 types 48 to 63 (Dolby
  Vision uses 62). The streams skip them first.
- Its AV1 parser panics on several damaged OBUs. `Av1Stream` checks the framing
  first. `ref_frame_sign_bias` starts at `LAST_FRAME`, unlike `order_hints`.
- `h265::Sps::max_dpb_size` is the level's maximum, not what the stream needs.

## FFmpeg's software decoders

- HEVC with 16-pixel coding tree blocks, deblocking and SAO: some frames have
  wrong chroma in FFmpeg 7.1 and 8.1, at every CPU level. They do not match the
  hashes x265 writes (`hash=1`). FFmpeg 9.1 is right. A decoder that differs from
  FFmpeg only there is not at fault.

## FFmpeg's conversions

- From `gbrap10`, `gbrap12` and `gbrap16` to the same without transparency, FFmpeg 7.1.6 changes
  nearly all samples a little, and 8.1.2 loses half of each row. By way of `rgba64le` both are exact.
- From `pal8` to `gbrp`, 7.1.6 is up to 2 off in many samples. By way of `rgb24` it is exact.

## Formats

- Open GOPs: pictures shown before a keyframe may follow it in the file and need
  the group before it. Starting at that keyframe, they cannot be decoded.
- An AV1 sample in MP4 may leave out the sequence header, which is in `av1C`.
- x264 at small sizes codes interlaced video as MBAFF frames.

## Containers

- **MP4 edit lists.** FFmpeg shows the first frame of a video track right after
  the list's delay, even if the edit starts a little before that frame. Frames
  outside the edit are decoded but dropped. `revontulet-demux` does the first and
  refuses files that need the second.
- **MP4 steps near 2^32.** FFmpeg reads `stts` steps above 2^32 - 480000 as
  corrections backwards. Such files are refused.
- **MP4 keyframes.** FFmpeg also counts samples in `stps` and in `sbgp` groups of
  the type `rap `. We only read `stss`, so seeks in such files start earlier.
- **Truncated or crafted files.** Every element must lie inside its parent, and
  samples must fit in the file. Otherwise a few bytes can claim millions of
  packets, or make the reader visit the same bytes again and again.
- **Jumps on hard disks.** A disk array read a film at 100 MB/s, but got only 30 MB/s further
  with a jump over each packet. Which way is faster is tried while the packets are listed.
- **Durations in Matroska.** FFmpeg 9 rounds the default duration to the file's
  time unit, older versions cut it off. We round.
- **Colour from the container.** FFmpeg lets it fill in what the video leaves
  out, but not alike: H.264 takes everything except the chroma location, AV1 all
  but the range, VP9 only primaries, transfer and chroma location, and HEVC
  nothing. An explicit "unspecified" in the video counts as said.
  FFmpeg 7.1 takes nothing for AV1; 8.1 does.
- **Full range in FFV1.** From FFmpeg 7 on, its encoder states that it takes the limited range
  alone, so FFmpeg squeezes samples of the full range into that. `-color_range pc` for the
  output keeps them, and lets Matroska say so.
- **Left crops in ffprobe.** Without `-flags unaligned` it reports a wider frame
  than ffmpeg writes.
- **Latency of HEVC in cros-codecs 0.0.6.** `Dpb::needs_bumping` compares with
  `sps_max_latency_increase_plus1` alone. The limit also has the number of reordered pictures
  in it (7-9). Streams that state the exact limit, as some discs do, came out in the wrong order.
- **Visible size in cros-codecs.** `visible_rectangle().max` is the size, not the
  lower right corner. Only clips cropped on the left or top show the difference.

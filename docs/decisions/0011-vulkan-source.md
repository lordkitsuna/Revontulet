# 0011. Frames from Vulkan

## Context

The Vulkan decoders take packets and give pictures. Scripts ask for frames by
number, want them exact, and want to know which decoder is at work.

## Decision

- `Decoder::Auto` tries Vulkan, then FFmpeg. Opening decodes the first frame:
  only that proves that the GPU can.
- One line per file on standard error names the decoder and why Vulkan was
  passed over. `Messages::Off` silences it.
- Packets carry their frame's number through the decoder. A frame out of its
  place, or of another size, is an error, never a guess.
- H.264 decoding starts at IDR pictures only.
- Reading in order keeps up to three frames ahead in work.
- Film grain is not applied. A file that asks for it goes to FFmpeg, unless the
  script removes grain.
- After a lost device, a reader opens it again once.

## Consequences

The decoder never changes after opening, so a later failure ends the script
and names the option that forces FFmpeg. The first opening visits every
keyframe; the index cache keeps the result.

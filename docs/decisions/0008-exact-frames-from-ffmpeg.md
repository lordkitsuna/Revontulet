# 0008. Exact frames from the ffmpeg program

## Context

Raw video from a pipe carries no times, and FFmpeg does not say where a seek
landed. Counting frames after a seek gives wrong frames.

## Decision

- `-stats_enc_post` prints each frame's time and size. Every frame's time must be
  the one the index lists.
- After a seek, the frame of the keyframe aimed at must arrive, or decoding starts
  over from the beginning. This catches late landings, and gradual refreshes,
  where FFmpeg holds frames back until they are complete.
- A seek aims one keyframe earlier than needed, in case a file marks a frame as a
  keyframe wrongly. This is caution: no test clip needs it.
- ffprobe's packets make the index. If they are ambiguous, or on request, FFmpeg
  decodes the whole file once, with the arguments used later. If frames lack
  times, they are counted, always from the beginning.
- FFmpeg may open only local files.
- `-export_side_data film_grain` turns film grain off.

## Consequences

Needs FFmpeg 6 or newer; 6.1, 7.1 and 8.1 are tested. Random access costs up to
two groups of pictures. Files whose picture size changes are errors.
